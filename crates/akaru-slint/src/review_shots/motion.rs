use std::{path::PathBuf, time::Duration};

use slint::{
    ComponentHandle, LogicalPosition, ModelRc, PhysicalSize, VecModel, platform::WindowEvent,
};

use super::{Shots, lockers, review_window, still, wide};
use crate::{
    Episode, ExtensionsData, HomeData, HomeRail, Motion, NavState, NavigationEdge,
    NavigationLabels, NoticeData, PageKind, ShellLayout,
};

const FRAME: Duration = Duration::from_millis(40);

impl Shots {
    pub(super) fn strip(&self, name: &str, frames: u32) {
        for frame in 0..frames {
            self.advance(FRAME);
            super::save(
                &self.output.join(format!("{name}-{frame:02}.png")),
                &self.pump,
                self.pump.window.size(),
            )
            .unwrap();
        }
    }
}

impl Shots {
    fn wheel(&self, distance: f32) {
        let position =
            LogicalPosition::new(self.size.width as f32 / 2.0, self.size.height as f32 / 2.0);

        self.ui
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position,
                delta_x: 0.0,
                delta_y: distance,
            });
        self.pump.run_for(Duration::from_millis(500));
    }
}

pub(super) fn motion_shots(folder: &str, size: PhysicalSize) -> Option<Shots> {
    let output = PathBuf::from(std::env::var_os("AKARU_REVIEW_SHOTS")?).join(folder);

    std::fs::create_dir_all(&output).unwrap();

    let (pump, ui, _context) = review_window(size.width, size.height);

    ui.global::<Motion>().set_live(true);
    ui.global::<ShellLayout>().set_edge(NavigationEdge::Top);
    ui.global::<ShellLayout>().set_navigation_transparency(40.0);

    Some(Shots {
        pump,
        ui,
        output,
        size,
    })
}

fn floating_navigation(folder: &str, width: u32, height: u32) {
    let shots = motion_shots(folder, PhysicalSize::new(width, height)).unwrap();
    let home = shots.ui.global::<HomeData>();

    shots.ui.set_page(PageKind::Home);
    crate::pages::home::show_banner(&home, lockers());
    shots.pump.run_for(Duration::from_secs(2));
    shots.take("home.png");

    shots.ui.global::<NavState>().set_more_open(true);
    shots.strip("more-open", 8);
    shots.take("more.png");
    shots.ui.global::<NavState>().set_more_open(false);
    shots.strip("more-close", 5);

    shots.ui.set_rail_current(4);
    shots.ui.set_page(PageKind::Schedule);
    shots.strip("to-schedule", 16);
    shots.take("schedule.png");
}

fn shelves() -> ModelRc<HomeRail> {
    let shelves: Vec<_> = (0..6)
        .map(|row| {
            let episodes: Vec<_> = (0..6)
                .map(|card| Episode {
                    thumbnail: still((row * 40 + card * 12) as u8),
                    ..wide(row * 6 + card, "Glass Harbor", 1, card + 1, "Fixture", 0.4)
                })
                .collect();

            HomeRail {
                row,
                kind: 1,
                title: format!("Shelf {}", row + 1).into(),
                episodes: ModelRc::new(VecModel::from(episodes)),
                ..Default::default()
            }
        })
        .collect();

    ModelRc::new(VecModel::from(shelves))
}

fn navigation_positions(folder: &str, width: u32, height: u32) {
    let shots = motion_shots(folder, PhysicalSize::new(width, height)).unwrap();
    let nav = shots.ui.global::<NavState>();
    let layout = shots.ui.global::<ShellLayout>();

    shots.ui.set_page(PageKind::Home);
    crate::pages::home::show_banner(&shots.ui.global::<HomeData>(), lockers());
    shots.ui.global::<HomeData>().set_rails(shelves());
    shots.ui.set_live_tv_enabled(true);
    shots.ui.global::<ExtensionsData>().set_update_count(1);
    shots.ui.global::<NoticeData>().set_unread(12);
    nav.set_downloads(2);

    for (edge, name) in [
        (NavigationEdge::Top, "top"),
        (NavigationEdge::Left, "left"),
        (NavigationEdge::Right, "right"),
        (NavigationEdge::Bottom, "bottom"),
    ] {
        layout.set_edge(edge);
        for (labels, label) in [
            (NavigationLabels::IconsOnly, "icons"),
            (NavigationLabels::Always, "names"),
        ] {
            layout.set_navigation_labels(labels);
            shots.take(&format!("{name}-{label}.png"));
        }

        let side = matches!(edge, NavigationEdge::Left | NavigationEdge::Right);

        if !side || height < 720 {
            nav.set_more_open(true);
            shots.take(&format!("{name}-more.png"));
            nav.set_more_open(false);
            shots.pump.run_for(Duration::from_millis(400));
        }

        shots.wheel(-260.0);
        shots.take(&format!("{name}-scrolled.png"));
        shots.wheel(-20_000.0);
        shots.take(&format!("{name}-end.png"));
        shots.wheel(20_000.0);
    }

    layout.set_edge(NavigationEdge::Top);
    shots.pump.run_for(Duration::from_millis(400));
    shots.ui.set_page(PageKind::Title);
    shots.pump.run_for(Duration::from_millis(900));
    shots.ui.set_page_visit(1);
    shots.strip("next-title", 12);
}

#[test]
#[ignore = "renders every navigation position into AKARU_REVIEW_SHOTS"]
fn review_navigation_positions_wide() {
    navigation_positions("positions-1920", 1920, 1080);
}

#[test]
#[ignore = "renders every navigation position into AKARU_REVIEW_SHOTS"]
fn review_navigation_positions_regular() {
    navigation_positions("positions-1440", 1440, 900);
}

#[test]
#[ignore = "renders every navigation position into AKARU_REVIEW_SHOTS"]
fn review_navigation_positions_compact() {
    navigation_positions("positions-1024", 1024, 640);
}

#[test]
#[ignore = "renders the floating navigation into AKARU_REVIEW_SHOTS"]
fn review_floating_navigation_wide() {
    floating_navigation("nav-1920", 1920, 1080);
}

#[test]
#[ignore = "renders the floating navigation into AKARU_REVIEW_SHOTS"]
fn review_floating_navigation_regular() {
    floating_navigation("nav-1440", 1440, 900);
}

#[test]
#[ignore = "renders the floating navigation into AKARU_REVIEW_SHOTS"]
fn review_floating_navigation_compact() {
    floating_navigation("nav-1024", 1024, 640);
}
