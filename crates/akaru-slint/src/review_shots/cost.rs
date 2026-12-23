use std::{path::PathBuf, time::Duration};

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{super::super::FRAME, SIZE, pages, settle, window};
use crate::{
    DownloadsData, HomeData, LibraryData, Motion, NavState, PageKind, ProfilesData, ShellLayout,
    screenshot::review_shots::Shots,
};

const SCREEN: u64 = SIZE.width as u64 * SIZE.height as u64;

#[derive(Clone, Copy, Debug)]
struct Budget {
    lasts: Duration,
    redraws: usize,
}

const PAGE_CHANGE: Budget = Budget {
    lasts: Duration::from_millis(1100),
    redraws: 70,
};
const PAGE_CHANGE_WITH_ARTWORK: Budget = Budget {
    lasts: Duration::from_millis(1400),
    redraws: 90,
};
const MENU_OPENS: Budget = Budget {
    lasts: Duration::from_millis(520),
    redraws: 32,
};
const MENU_CLOSES: Budget = Budget {
    lasts: Duration::from_millis(480),
    redraws: 30,
};
const SELECTION_GLIDES: Budget = Budget {
    lasts: Duration::from_millis(800),
    redraws: 50,
};
const SAME_ROWS: Budget = Budget {
    lasts: Duration::from_millis(50),
    redraws: 3,
};
const WITHOUT_MOTION: Budget = Budget {
    lasts: Duration::from_millis(50),
    redraws: 3,
};

fn stage(test: impl FnOnce(&Shots)) {
    let (pump, ui, _context) = window(SIZE);

    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size: SIZE,
    };

    pages::show_home(&shots);
    settle(&shots.pump, FRAME).expect("Home settles");
    test(&shots);
}

fn measure(shots: &Shots, name: &str, budget: Budget, act: impl FnOnce(&Shots)) {
    act(shots);

    let (lasted, work) = settle(&shots.pump, FRAME).expect("the change comes to rest");

    println!(
        "{name}: {} redraws over {} ms, {:.1} screens painted",
        work.redraws,
        lasted.as_millis(),
        work.painted as f64 / SCREEN as f64
    );

    assert!(
        lasted <= budget.lasts && work.redraws <= budget.redraws,
        "{name} took {lasted:?} and {work:?}, allowed {budget:?}"
    );
}

#[test]
fn a_page_change_ends_soon() {
    stage(|shots| {
        for (page, rail, budget) in [
            (PageKind::Schedule, 4, PAGE_CHANGE),
            (PageKind::Settings, 22, PAGE_CHANGE),
            (PageKind::Library, 1, PAGE_CHANGE_WITH_ARTWORK),
            (PageKind::Home, 0, PAGE_CHANGE_WITH_ARTWORK),
        ] {
            measure(shots, &format!("page to {page:?}"), budget, |shots| {
                shots.ui.set_rail_current(rail);
                shots.ui.set_page(page);
            });
        }
    });
}

#[test]
fn a_menu_opens_and_closes_soon() {
    stage(|shots| {
        let bar = shots.ui.global::<NavState>();
        let profiles = shots.ui.global::<ProfilesData>();

        measure(shots, "more menu opens", MENU_OPENS, |_| {
            bar.set_more_open(true);
        });
        measure(shots, "more menu closes", MENU_CLOSES, |_| {
            bar.set_more_open(false);
        });
        measure(shots, "profile menu opens", MENU_OPENS, |_| {
            profiles.set_menu_open(true);
        });
        measure(shots, "profile menu closes", MENU_CLOSES, |_| {
            profiles.set_menu_open(false);
        });
    });
}

#[test]
fn a_selection_glides_and_stops() {
    stage(|shots| {
        for rail in [1, 6, 5, 0] {
            measure(
                shots,
                &format!("selection to {rail}"),
                SELECTION_GLIDES,
                |shots| shots.ui.set_rail_current(rail),
            );
        }
    });
}

#[test]
fn reduced_motion_costs_almost_nothing() {
    stage(|shots| {
        shots.ui.global::<ShellLayout>().set_reduced_motion(true);
        settle(&shots.pump, FRAME);

        assert!(!shots.ui.global::<Motion>().get_on());

        measure(shots, "still page change", WITHOUT_MOTION, |shots| {
            shots.ui.set_rail_current(4);
            shots.ui.set_page(PageKind::Schedule);
        });
        measure(shots, "still menu", WITHOUT_MOTION, |shots| {
            shots.ui.global::<NavState>().set_more_open(true);
        });
        measure(shots, "still selection", WITHOUT_MOTION, |shots| {
            shots.ui.set_rail_current(6);
        });
    });
}

fn written_again<T: Clone + 'static>(rows: &ModelRc<T>) {
    for index in 0..rows.row_count() {
        rows.set_row_data(index, rows.row_data(index).unwrap());
    }
}

fn copied<T: Clone + 'static>(rows: &ModelRc<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows.iter().collect::<Vec<_>>()))
}

#[test]
fn a_refresh_with_the_same_rows_moves_nothing() {
    stage(|shots| {
        let home = shots.ui.global::<HomeData>();
        let downloads = shots.ui.global::<DownloadsData>();
        let library = shots.ui.global::<LibraryData>();

        measure(shots, "same Home rows", SAME_ROWS, |_| {
            written_again(&home.get_rails());
            home.set_continue_watching(copied(&home.get_continue_watching()));
        });

        pages::show_downloads(shots);
        settle(&shots.pump, FRAME).expect("Downloads settles");
        measure(shots, "same download rows", SAME_ROWS, |_| {
            downloads.set_queue(copied(&downloads.get_queue()));
            downloads.set_saved(copied(&downloads.get_saved()));
        });

        pages::show_library(shots);
        settle(&shots.pump, FRAME).expect("the Library settles");
        measure(shots, "same Library rows", SAME_ROWS, |_| {
            written_again(&library.get_posters());
        });
    });
}
