use super::*;
use slint::platform::PointerEventButton;

#[test]
fn watched_grid_narrow() {
    check_grid(1024, 640);
}

#[test]
fn watched_grid_full() {
    check_grid(1440, 900);
}

fn check_grid(width: u32, height: u32) {
    let size = PhysicalSize::new(width, height);
    let (pump, ui, _context) = review_window(width, height);
    ui.global::<ShellLayout>().set_reduced_motion(true);
    ui.set_page(PageKind::Title);
    let data = ui.global::<TitleData>();
    data.set_header(TitleHeader {
        title: "Signal over the Sound".into(),
        kind: "Show".into(),
        format_line: "2025 · Season 1".into(),
        playable: true,
        cover: music_art(4, false),
        banner: still(116),
        ..Default::default()
    });
    let mut art = SharedPixelBuffer::<Rgba8Pixel>::new(320, 180);
    for (i, p) in art.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i % 320, i / 320);
        *p = if y > 115 + x % 37 / 3 {
            Rgba8Pixel::new(109, 47, 86, 255)
        } else if (x as i32 - 222).pow(2) + (y as i32 - 67).pow(2) < 900 {
            Rgba8Pixel::new(255, 235, 184, 255)
        } else {
            Rgba8Pixel::new(246, 131, 82, 255)
        };
    }
    let sunset = Image::from_rgba8(art);
    let rows = |seen: bool| {
        ModelRc::new(VecModel::from(
            (1..=12)
                .map(|id| crate::EpisodeRow {
                    key: id,
                    number: id,
                    title: [
                        "Last light",
                        "Open water",
                        "Night watch",
                        "On the horizon",
                        "A long way home",
                        "First contact",
                    ][(id - 1) as usize % 6]
                        .into(),
                    label: match id {
                        3 | 9 => "Season 1 · Episode 3 · Extended edition".into(),
                        5 | 11 => "".into(),
                        _ => format!("Episode {id}").into(),
                    },
                    length: if id == 3 || id == 9 {
                        "1h 48m".into()
                    } else {
                        "24m".into()
                    },
                    summary: "A signal arrives just before the storm.".into(),
                    progress: if id % 6 == 2 { 0.46 } else { 0. },
                    watched: match id % 6 {
                        1 => seen,
                        3 | 5 => true,
                        _ => false,
                    },
                    playable: true,
                    thumbnail: match id % 6 {
                        1 | 4 => sunset.clone(),
                        5 => Image::default(),
                        _ => still(40),
                    },
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        ))
    };
    let played = Rc::new(RefCell::new(Vec::new()));
    let log = played.clone();
    data.on_play_episode(move |id| log.borrow_mut().push(id));
    let frame = |name: &str| {
        pump.step();
        pump.clock
            .set(pump.clock.get() + Duration::from_millis(650));
        pump.window.request_redraw();
        pump.step();
        if let Some(dir) = std::env::var_os("AKARU_REVIEW_SHOTS") {
            save(
                &PathBuf::from(dir).join(format!("watched-{width}-{name}.png")),
                &pump,
                size,
            )
            .unwrap();
        }
        pump.pixels.borrow().clone()
    };
    data.set_episodes(rows(false));
    pump.run_for(Duration::from_millis(340));
    data.set_scroll(if width == 1024 { -310. } else { -384. });
    pump.run_for(Duration::from_millis(420));
    let reference = frame("reference");
    let w = width as usize;
    // Locate the first sunset thumbnail by its flat sky, independent of shell gutters.
    let sky = |p: &slint::Rgb8Pixel| {
        p.r.abs_diff(246) < 4 && p.g.abs_diff(131) < 4 && p.b.abs_diff(82) < 4
    };
    let (y0, row) = reference
        .chunks_exact(w)
        .enumerate()
        .find(|(_, row)| row.iter().filter(|p| sky(p)).count() > 75)
        .expect("sunset thumbnail visible");
    let x = row.iter().position(sky).unwrap() + 55;
    let y = y0 + 37;
    let at = y * w + x;
    data.set_episodes(rows(true));
    let idle = frame("idle");
    let delta = reference[at].r.saturating_sub(idle[at].r);
    assert!(
        (22..=60).contains(&delta),
        "mild art tint at {width}: {delta}"
    );
    let status_pixels = |frame: &[slint::Rgb8Pixel]| {
        frame
            .chunks_exact(w)
            .skip(y0.saturating_sub(22))
            .take(125)
            .flat_map(|row| &row[x + 100..x + 340])
            .filter(|p| p.g > 130 && p.g.saturating_sub(p.r) > 35 && p.g.saturating_sub(p.b) > 16)
            .count()
    };
    assert!(
        status_pixels(&idle) > status_pixels(&reference) + 20,
        "watched metadata label at {width}"
    );
    let pointer = |x: usize, y: usize| {
        let position = LogicalPosition::new(x as f32, y as f32);
        ui.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        position
    };
    let position = pointer(x, y);
    let hover = frame("hover");
    assert!(hover[at].r > idle[at].r + 12);
    let button = PointerEventButton::Left;
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    pump.step();
    assert_eq!(&*played.borrow(), &[1]);
    pointer(5, 5);
    let ids = ui.global::<Ids>();
    let focus = ui.global::<FocusState>();
    focus.set_section(ids.get_title());
    focus.set_row(ids.get_title_episodes_row());
    focus.set_item(1);
    focus.set_index(0);
    focus.set_visible(true);
    let focused = frame("focus");
    assert!(focused[at].r > idle[at].r + 12);
    focus.set_visible(false);
    data.set_scroll(-670.);
    pump.run_for(Duration::from_millis(370));
    frame("lower");
}
