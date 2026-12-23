use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use slint::{
    ComponentHandle, LogicalPosition, ModelRc, PhysicalSize, VecModel,
    platform::{Key, PointerEventButton, WindowEvent},
    private_unstable_api::re_exports::SlintContext,
};

use super::{Pump, find, rail, reading_art, review_window, save, wide};
use crate::{
    AppWindow, BrowseMemory, FocusState, HomeData, HomeRail, HoverCard, Ids, PageKind, Poster,
    ShellLayout,
};

const EPISODES: f32 = 240.;
const POSTERS: f32 = 540.;

struct Shelves {
    pump: Pump,
    ui: AppWindow,
    _context: SlintContext,
    offsets: Rc<RefCell<HashMap<i32, f32>>>,
    opened: Rc<Cell<i32>>,
}

impl Shelves {
    fn new(width: u32, height: u32) -> Self {
        let (pump, ui, context) = review_window(width, height);
        let ids = ui.global::<Ids>();
        let home = ui.global::<HomeData>();
        let shows = [
            "Lost Signal",
            "Night Train",
            "The Last Gate",
            "Skyward",
            "Low Tide",
            "After Dark",
            "Glass Forest",
            "Midsummer",
            "Sea of Stars",
            "Embers",
            "Outpost",
            "Wind Chimes",
        ];
        let episodes = shows
            .iter()
            .enumerate()
            .map(|(index, series)| {
                wide(
                    index as i32 + 1,
                    series,
                    1,
                    index as i32 + 2,
                    "The Crossing",
                    0.3 + (index % 5) as f32 * 0.12,
                )
            })
            .collect::<Vec<_>>();
        let posters = shows
            .iter()
            .enumerate()
            .map(|(index, title)| Poster {
                id: index as i32 + 1,
                title: (*title).into(),
                season: "Series".into(),
                format_line: "Series".into(),
                action: "Play".into(),
                cover: reading_art((index * 67 % 255) as u8),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let offsets = Rc::new(RefCell::new(HashMap::new()));
        let opened = Rc::new(Cell::new(0));

        home.set_rails(ModelRc::new(VecModel::from(vec![
            rail(
                1,
                ids.get_home_continue_row(),
                "Continue watching",
                episodes.clone(),
            ),
            HomeRail {
                row: ids.get_home_rail_row(),
                title: "Popular".into(),
                posters: ModelRc::new(VecModel::from(posters)),
                ..Default::default()
            },
            rail(1, ids.get_home_aired_row(), "Recently aired", episodes),
        ])));
        ui.set_page(PageKind::Home);
        ui.global::<BrowseMemory>().on_remember({
            let offsets = offsets.clone();
            move |_, row, x| {
                offsets.borrow_mut().insert(row, x);
            }
        });
        home.on_open_episode({
            let opened = opened.clone();
            move |id| opened.set(id)
        });
        home.on_open_title({
            let opened = opened.clone();
            move |id| opened.set(id)
        });
        ui.on_open_title({
            let opened = opened.clone();
            move |id| opened.set(id)
        });
        pump.step();
        pump.step();
        Self {
            pump,
            ui,
            _context: context,
            offsets,
            opened,
        }
    }

    fn card(&self, title: &str, y: f32) -> f32 {
        find::all_starting_with(&self.ui, title)
            .into_iter()
            .find(|card| (card.min_y()..card.max_y()).contains(&y))
            .unwrap()
            .center()
            .x
    }

    fn send(&self, event: WindowEvent) {
        self.ui.window().dispatch_event(event);
        self.pump.step();
    }

    fn move_to(&self, x: f32, y: f32) {
        self.send(WindowEvent::PointerMoved {
            position: LogicalPosition::new(x, y),
        });
    }

    fn press(&self, x: f32, y: f32) {
        self.move_to(x, y);
        self.send(WindowEvent::PointerPressed {
            position: LogicalPosition::new(x, y),
            button: PointerEventButton::Left,
        });
    }

    fn release(&self, x: f32, y: f32) {
        self.send(WindowEvent::PointerReleased {
            position: LogicalPosition::new(x, y),
            button: PointerEventButton::Left,
        });
    }

    fn wheel(&self, y: f32, dx: f32, dy: f32) {
        self.send(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(490., y),
            delta_x: dx,
            delta_y: dy,
        });
    }

    fn advance(&self, ms: u64) {
        self.pump
            .clock
            .set(self.pump.clock.get() + Duration::from_millis(ms));
        self.pump.step();
    }

    fn x(&self, y: f32) -> f32 {
        let ids = self.ui.global::<Ids>();
        let row = if y == EPISODES {
            ids.get_home_continue_row()
        } else {
            ids.get_home_rail_row()
        };
        self.offsets.borrow().get(&row).copied().unwrap_or_default()
    }

    fn check_x(&self, y: f32, expected: f32) {
        let x = self.x(y);

        assert!(
            (x - expected).abs() < 0.1,
            "rail at {y} moved to {x}, expected {expected}"
        );
    }
}

#[test]
fn quick_drags_track_immediately_and_lock_the_axis() {
    let s = Shelves::new(1440, 900);

    s.ui.global::<ShellLayout>().set_reduced_motion(true);
    for y in [EPISODES, POSTERS] {
        s.press(490., y);
        s.move_to(488., y);
        s.check_x(y, 0.);
        s.move_to(485., y);
        s.check_x(y, -1.);
        s.move_to(430., y - 12.);
        s.check_x(y, -56.);
        s.move_to(380., y - 26.);
        s.check_x(y, -106.);
        s.release(380., y - 26.);
        s.advance(400);
        s.check_x(y, -106.);

        assert_eq!(s.ui.global::<HomeData>().get_scroll(), 0.);
        assert_eq!(s.opened.get(), 0);
    }
}

#[test]
fn short_pulls_do_not_open_cards_but_clicks_do() {
    let s = Shelves::new(1440, 900);
    for y in [EPISODES, POSTERS] {
        let card = s.card("Night Train", y);

        s.press(card, y);
        s.move_to(card - 7., y);
        s.release(card - 7., y);

        assert_eq!(s.opened.get(), 0);

        s.press(card, y);
        s.move_to(card + 1., y + 2.);
        s.release(card + 1., y + 2.);

        assert_eq!(s.opened.replace(0), 2);

        s.press(card, y);
        s.release(card - 23., y);

        assert_eq!(s.opened.get(), 0);
    }
}

#[test]
fn preview_yields_to_drag_and_returns_over_the_new_poster() {
    let s = Shelves::new(1440, 900);

    s.ui.global::<crate::Motion>().set_live(true);

    let hover = s.ui.global::<HoverCard>();
    let card = s.card("Night Train", POSTERS);

    s.press(card, POSTERS);

    assert!(hover.get_open());
    assert_eq!(hover.get_poster().id, 2);

    s.move_to(card - 9., POSTERS);

    assert!(!hover.get_open());

    s.check_x(POSTERS, -5.);
    s.move_to(card - 266., POSTERS);

    assert!(!hover.get_open());

    s.check_x(POSTERS, -262.);
    s.release(card - 266., POSTERS);

    let released = s.x(POSTERS);

    s.advance(100);

    assert!(s.x(POSTERS) < released);
    assert!(!hover.get_open());

    s.advance(600);

    let settled = s.x(POSTERS);

    assert!((-520.0..-262.).contains(&settled));
    assert!(
        !hover.get_open()
            || (hover.get_x()..hover.get_x() + hover.get_width()).contains(&(card - 266.))
    );

    s.move_to(card, POSTERS);

    assert!(hover.get_open());
    assert!(hover.get_poster().id >= 3);
    assert_eq!(s.opened.get(), 0);
}

#[test]
fn dragging_a_preview_action_or_a_gap_never_plays_a_title() {
    let s = Shelves::new(1440, 900);
    let hover = s.ui.global::<HoverCard>();
    let action_y = 650.;
    let card = s.card("Night Train", POSTERS);

    s.ui.global::<ShellLayout>().set_reduced_motion(true);
    s.press(card, action_y);

    assert!(hover.get_open());

    s.move_to(card - 100., action_y);
    s.release(card - 100., action_y);
    s.check_x(POSTERS, -96.);

    assert_eq!(s.opened.get(), 0);

    s.advance(200);

    let gap = (s.card("Lost Signal", POSTERS) + s.card("Night Train", POSTERS)) / 2.;

    s.press(gap, POSTERS);
    s.move_to(gap - 54., POSTERS);
    s.release(gap - 54., POSTERS);
    s.check_x(POSTERS, -146.);

    assert_eq!(s.opened.get(), 0);

    s.advance(200);

    let card = s.card("Night Train", POSTERS);

    s.press(card, action_y);
    s.release(card, action_y);

    assert_eq!(s.opened.get(), 2);
}

#[test]
fn grabbing_a_coasting_row_stops_it_and_a_paused_release_stays_put() {
    let s = Shelves::new(1440, 900);

    s.ui.global::<crate::Motion>().set_live(true);

    s.press(755., EPISODES);
    s.move_to(683., EPISODES);
    s.move_to(571., EPISODES);
    s.release(571., EPISODES);
    s.advance(32);

    assert!(s.x(EPISODES) < -180.);

    s.press(500., EPISODES);

    let stopped = s.x(EPISODES);

    s.advance(400);
    s.check_x(EPISODES, stopped);
    s.move_to(426., EPISODES);
    s.advance(100);
    s.release(426., EPISODES);
    s.advance(400);
    s.check_x(EPISODES, stopped - 70.);

    assert_eq!(s.opened.get(), 0);
}

#[test]
fn vertical_pulls_over_preview_and_episode_move_only_the_page() {
    let s = Shelves::new(1440, 900);
    let page = s.ui.global::<HomeData>();
    for y in [POSTERS, EPISODES] {
        page.set_scroll(0.);
        s.advance(300);
        s.press(490., y);
        s.move_to(476., y - 40.);
        s.move_to(450., y - 90.);

        assert!(page.get_scroll() < -70.);
        assert!(!s.ui.global::<HoverCard>().get_open());

        s.release(450., y - 90.);
        s.check_x(y, 0.);

        assert_eq!(s.opened.get(), 0);
    }
}

#[test]
fn wheel_uses_dominant_direction_and_shift_and_keeps_fractional_motion() {
    let s = Shelves::new(1440, 900);
    let page = s.ui.global::<HomeData>();
    for y in [EPISODES, POSTERS] {
        page.set_scroll(0.);
        s.advance(350);
        s.move_to(490., y);
        for _ in 0..4 {
            s.wheel(y, -7.25, -0.5);
        }
        s.advance(350);
        s.check_x(y, -29.);

        assert_eq!(page.get_scroll(), 0.);

        s.send(WindowEvent::KeyPressed {
            text: Key::Shift.into(),
        });
        s.wheel(y, 0., -27.5);
        s.send(WindowEvent::KeyReleased {
            text: Key::Shift.into(),
        });
        s.advance(350);
        s.check_x(y, -56.5);

        assert_eq!(page.get_scroll(), 0.);

        s.wheel(y, -2., -50.);
        s.advance(350);
        s.check_x(y, -56.5);

        assert!(page.get_scroll() < -25.);
    }
}

#[test]
fn edges_reverse_immediately_and_release_outside_cancels_the_drag() {
    let s = Shelves::new(1440, 900);
    let end = s.ui.get_browsing_content_width()
        - 11. * s.ui.get_browse_episode_pitch()
        - s.ui.get_browse_episode_size();

    s.press(490., EPISODES);
    s.move_to(690., EPISODES);
    s.check_x(EPISODES, 0.);
    s.move_to(670., EPISODES);
    s.check_x(EPISODES, -20.);
    s.move_to(-3000., EPISODES);
    s.check_x(EPISODES, end);
    s.move_to(-2990., EPISODES);
    s.check_x(EPISODES, end + 10.);
    s.send(WindowEvent::PointerExited);
    s.release(-2990., EPISODES);
    s.advance(400);
    s.check_x(EPISODES, end + 10.);

    assert_eq!(s.opened.get(), 0);

    s.press(490., EPISODES);
    s.release(490., EPISODES);

    assert!(s.opened.get() > 0);
}

#[test]
fn held_drag_respects_reduced_motion_memory_and_focus() {
    let s = Shelves::new(1440, 900);
    let ids = s.ui.global::<Ids>();
    let memory = s.ui.global::<BrowseMemory>();
    let focus = s.ui.global::<FocusState>();

    s.ui.global::<ShellLayout>().set_reduced_motion(true);
    s.press(490., EPISODES);
    s.advance(600);
    s.move_to(460., EPISODES);
    s.move_to(415., EPISODES);

    let x = s.x(EPISODES);

    s.release(415., EPISODES);
    s.advance(500);

    assert!(x < -65.);

    s.check_x(EPISODES, x);

    assert_eq!(s.opened.get(), 0);

    focus.set_section(ids.get_home());
    focus.set_row(ids.get_home_continue_row());
    focus.set_index(11);
    focus.set_visible(true);
    s.pump.step();

    assert!(s.x(EPISODES) < -1000.);

    focus.set_visible(false);

    let row = ids.get_home_continue_row();

    memory.on_recall(move |_, r| if r == row { x } else { 0. });
    memory.set_revision(1);
    s.pump.step();
    s.check_x(EPISODES, x);
}

#[test]
#[ignore = "renders the episode and poster drag sequences into AKARU_REVIEW_SHOTS"]
fn review_carousel_drag() {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS").unwrap());
    let size = match std::env::var("AKARU_REVIEW_SIZE").as_deref() {
        Ok("1024x640") => PhysicalSize::new(1024, 640),
        _ => PhysicalSize::new(1440, 900),
    };
    let s = Shelves::new(size.width, size.height);
    for (name, y) in [("continue-watching", EPISODES), ("posters", POSTERS)] {
        let scroll = if y == POSTERS {
            if size.height == 640 { -370. } else { -170. }
        } else {
            0.
        };
        let at = y + scroll;

        s.ui.global::<HomeData>().set_scroll(scroll);
        s.advance(500);
        s.press(755., at);
        for (frame, x) in [755., 683., 571., 439., 323.].into_iter().enumerate() {
            s.move_to(x, at);
            save(
                &output.join(format!("{name}-{}x{}-{frame}.png", size.width, size.height)),
                &s.pump,
                size,
            )
            .unwrap();
        }
        s.release(323., at);
        s.advance(450);
        save(
            &output.join(format!("{name}-{}x{}-5.png", size.width, size.height)),
            &s.pump,
            size,
        )
        .unwrap();
    }
}

#[test]
#[ignore = "times offline Home shelves and a 2000 title library"]
fn review_browse_scroll() {
    use slint::Model;

    let s = Shelves::new(1440, 900);
    let home = s.ui.global::<HomeData>();
    let library = s.ui.global::<crate::LibraryData>();
    let rails = home.get_rails();
    let posters = rails.row_data(1).unwrap().posters;
    let art = super::lockers();

    s.ui.global::<crate::Motion>().set_live(true);
    s.ui.global::<ShellLayout>()
        .set_edge(crate::NavigationEdge::Top);
    home.set_banner(art.clone());
    home.set_rails(ModelRc::new(VecModel::from(
        (0..10)
            .map(|i| HomeRail {
                row: i,
                ..rails.row_data(i as usize % 2).unwrap()
            })
            .collect::<Vec<_>>(),
    )));
    library.set_banner(art.clone());
    library.set_posters(ModelRc::new(VecModel::from(
        (0..2000)
            .map(|id| Poster {
                id,
                ..posters.row_data(id as usize % posters.row_count()).unwrap()
            })
            .collect::<Vec<_>>(),
    )));
    s.ui.global::<crate::BackdropSpotlightData>()
        .set_item(crate::Slide {
            id: 1,
            title: "Night Train".into(),
            synopsis: "A train disappears on a winter night.".into(),
            banner: art,
            cover: reading_art(60),
            ..Default::default()
        });

    for page in [PageKind::Home, PageKind::Library] {
        s.ui.set_page(page);
        for _ in 0..6 {
            s.advance(400);
        }

        let mut times = Vec::new();

        for frame in 0..100 {
            let start = std::time::Instant::now();
            let y = -(frame as f32 * 24.);

            if page == PageKind::Home {
                home.set_scroll(y);
            } else {
                library.set_scroll(y);
            }
            s.pump.window.request_redraw();
            s.pump.step();
            times.push(start.elapsed());
        }
        println!("{page:?} {}", crate::bench::Spread::of(times).unwrap());
    }
}

#[test]
fn shelf_arrows_move_a_page_and_keyboard_reveal_glides_back() {
    let s = Shelves::new(1440, 900);
    let focus = s.ui.global::<FocusState>();
    let ids = s.ui.global::<Ids>();
    let pitch = s.ui.get_browse_episode_pitch();

    let page = (s.ui.get_browsing_content_width() / pitch).round() * pitch;

    s.ui.global::<crate::Motion>().set_live(true);
    s.move_to(1220., EPISODES);
    s.press(1400., EPISODES);
    s.release(1400., EPISODES);
    s.advance(90);

    assert!((-page..0.).contains(&s.x(EPISODES)));

    s.advance(480);
    s.check_x(EPISODES, -page);
    focus.set_section(ids.get_home());
    focus.set_row(ids.get_home_continue_row());
    focus.set_index(0);
    focus.set_visible(true);
    s.pump.step();
    s.advance(90);

    assert!(s.x(EPISODES) > -page && s.x(EPISODES) < 0.);

    s.advance(480);
    s.check_x(EPISODES, 0.);

    assert_eq!(s.opened.get(), 0);
}

#[test]
fn a_portrait_only_hover_preview_fills_the_frame_and_uses_the_available_height() {
    use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

    let (pump, ui, _context) = review_window(1024, 640);
    let mut art = SharedPixelBuffer::<Rgba8Pixel>::new(80, 160);

    art.make_mut_slice().fill(Rgba8Pixel::new(246, 30, 30, 255));
    ui.set_page(PageKind::Home);
    pump.step();
    ui.global::<HoverCard>().invoke_show_for(
        Poster {
            id: 1,
            title: "Glass Harbor".into(),
            action: "View title".into(),
            format_line: "Tomorrow at 18:00".into(),
            cover: Image::from_rgba8(art),
            ..Default::default()
        },
        270.,
        155.,
        190.,
        324.,
        0,
    );
    pump.step();

    let pixels = pump.pixels.borrow();
    for x in [275, 365, 454] {
        for y in [182, 240, 318] {
            let pixel = pixels[y * 1024 + x];

            assert!(
                pixel.r > 120 && pixel.g < 50,
                "unfilled preview at {x}, {y}"
            );
        }
    }
}
