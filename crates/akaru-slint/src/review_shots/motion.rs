use std::{path::PathBuf, time::Duration};

use slint::{ComponentHandle, PhysicalSize};

use super::{Shots, lockers, review_window};
use crate::{HomeData, Motion, NavState, NavigationEdge, PageKind, ShellLayout};

const FRAME: Duration = Duration::from_millis(40);

impl Shots {
    pub(super) fn strip(&self, name: &str, frames: u32) {
        for frame in 0..frames {
            self.advance(FRAME);
            super::save(
                &self.output.join(format!("{name}-{frame:02}.png")),
                &self.pump,
                self.size,
            )
            .unwrap();
        }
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
