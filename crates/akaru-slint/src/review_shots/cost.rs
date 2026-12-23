use std::{ops::ControlFlow, path::PathBuf, time::Duration};

use i_slint_core::{items::ImageItem, properties::PropertyTracker, window::WindowInner};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{super::super::FRAME, SIZE, pages, settle, step, window};
use crate::{
    DownloadsData, HomeData, LibraryData, MangaData, Motion, NavState, PageKind, ProfilesData,
    ShellLayout, Styles,
    pages::manga::publish_rows,
    screenshot::review_shots::{
        Shots,
        reading_shots::{reading_art, show_manga},
    },
    styles::STYLES,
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
const KEPT_LIGHT: f64 = 0.6;
const PAGE_TURN: Duration = Duration::from_millis(350);
const MENU_OPENS: Budget = Budget {
    lasts: Duration::from_millis(520),
    redraws: 32,
};
const MENU_CLOSES: Budget = Budget {
    lasts: Duration::from_millis(480),
    redraws: 30,
};
const LINK_LIGHTS_UP: Budget = Budget {
    lasts: Duration::from_millis(680),
    redraws: 42,
};
const LINK_FADES: Budget = Budget {
    lasts: Duration::from_millis(720),
    redraws: 45,
};
const SELECTION_GLIDES: Budget = Budget {
    lasts: Duration::from_millis(800),
    redraws: 50,
};
const SHELF_CHANGES: Budget = Budget {
    lasts: Duration::from_millis(1400),
    redraws: 90,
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
fn home_opens_soon_in_every_style() {
    stage(|shots| {
        let styles = shots.ui.global::<Styles>();

        for style in STYLES {
            styles.set_key(style.key.into());
            shots.ui.set_rail_current(4);
            shots.ui.set_page(PageKind::Schedule);
            settle(&shots.pump, FRAME).expect("the Schedule settles");

            let name = format!("Home in {}", style.name);

            measure(shots, &name, PAGE_CHANGE_WITH_ARTWORK, |shots| {
                shots.ui.set_rail_current(0);
                shots.ui.set_page(PageKind::Home);
            });
        }
    });
}

fn artwork_brightness(shots: &Shots) -> f64 {
    let pixels = shots.pump.pixels.borrow();
    let width = SIZE.width as usize;

    let (total, count) = pixels
        .chunks_exact(width)
        .skip(80)
        .take(320)
        .flat_map(|row| row[width * 3 / 5..width - 40].iter().step_by(7))
        .fold((0u64, 0u64), |(total, count), pixel| {
            let sum = u64::from(pixel.r) + u64::from(pixel.g) + u64::from(pixel.b);

            (total + sum, count + 1)
        });

    total as f64 / (3 * count) as f64
}

struct PageTurn {
    lasted: Duration,
    before: f64,
    dimmest: f64,
    after: f64,
}

fn turn_page(
    shots: &Shots,
    turn: impl FnOnce(&Shots),
    late: impl Fn(&Shots, Duration),
) -> PageTurn {
    let before = artwork_brightness(shots);
    let mut dimmest = before;
    let mut elapsed = Duration::ZERO;
    let mut lasted = Duration::ZERO;

    turn(shots);

    while elapsed < Duration::from_millis(1500) {
        step(&shots.pump, FRAME);
        elapsed += FRAME;
        late(shots, elapsed);

        if shots.ui.get_page_presence() < 1.0 {
            lasted = elapsed;
        }

        dimmest = dimmest.min(artwork_brightness(shots));
    }

    PageTurn {
        lasted,
        before,
        dimmest,
        after: artwork_brightness(shots),
    }
}

#[test]
fn a_page_change_is_short_and_never_drops_the_artwork() {
    stage(|shots| {
        let library = shots.ui.global::<LibraryData>();
        let artwork = library.get_banner();
        let nothing = |_: &Shots, _: Duration| {};

        pages::show_library(shots);
        settle(&shots.pump, FRAME).expect("the Library settles");

        let banner = library.get_banner();
        let arrive_late = |shots: &Shots, elapsed: Duration| {
            if elapsed > Duration::from_millis(300) {
                shots.ui.global::<LibraryData>().set_banner(banner.clone());
            }
        };

        let turns = [
            (
                "Library to Title",
                turn_page(shots, pages::show_title, nothing),
            ),
            (
                "Title to Discover",
                turn_page(shots, pages::show_discover, nothing),
            ),
            (
                "Discover to a Library whose picture comes late",
                turn_page(
                    shots,
                    |shots| {
                        pages::show_featured(shots);
                        pages::show_library(shots);
                        shots.ui.global::<LibraryData>().set_banner(artwork.clone());
                    },
                    arrive_late,
                ),
            ),
        ];

        for (name, turn) in turns {
            println!(
                "{name}: {} ms, artwork {:.0} to {:.0}, dimmest {:.0}",
                turn.lasted.as_millis(),
                turn.before,
                turn.after,
                turn.dimmest
            );

            assert!(turn.lasted <= PAGE_TURN, "{name} took {:?}", turn.lasted);
            assert!(
                turn.dimmest >= KEPT_LIGHT * turn.before.min(turn.after),
                "{name} fell to {:.1} between {:.1} and {:.1}",
                turn.dimmest,
                turn.before,
                turn.after
            );
        }
    });
}

#[test]
fn a_menu_opens_and_closes_soon() {
    stage(|shots| {
        let bar = shots.ui.global::<NavState>();
        let profiles = shots.ui.global::<ProfilesData>();

        measure(shots, "more menu opens", LINK_LIGHTS_UP, |_| {
            bar.set_more_open(true);
        });
        measure(shots, "more menu closes", LINK_FADES, |_| {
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
fn a_shelf_change_on_stage_ends_soon() {
    stage(|shots| {
        let home = shots.ui.global::<HomeData>();

        shots.ui.global::<Styles>().set_key("stage".into());
        settle(&shots.pump, FRAME).expect("Stage settles");

        for scroll in [-340.0, 0.0] {
            measure(shots, "shelf change", SHELF_CHANGES, |_| {
                home.set_scroll(scroll);
            });
        }
        measure(shots, "same rows on Stage", SAME_ROWS, |_| {
            home.set_rails(copied(&home.get_rails()));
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

#[test]
fn scrolling_keeps_the_same_cover_until_its_poster_changes() {
    stage(|shots| {
        pages::show_library(shots);
        settle(&shots.pump, FRAME).expect("the Library settles");

        let library = shots.ui.global::<LibraryData>();
        let rows = library.get_posters();
        let mut poster = rows.row_data(0).unwrap();
        let root = WindowInner::from_pub(shots.ui.window())
            .window_item_rc()
            .unwrap();

        let cover = root
            .visit_descendants(|item| {
                if let Some(image) = item.downcast::<ImageItem>()
                    && image.as_pin_ref().source() == poster.cover
                {
                    return ControlFlow::Break(image);
                }
                ControlFlow::Continue(())
            })
            .expect("the first poster has a cover");
        let cached = Box::pin(PropertyTracker::<false>::default());

        cached.as_ref().evaluate(|| cover.as_pin_ref().source());
        library.set_scroll(-24.0);
        step(&shots.pump, FRAME);

        assert!(!cached.is_dirty());

        poster.cover = reading_art(42);
        rows.set_row_data(0, poster.clone());
        step(&shots.pump, FRAME);

        assert!(cached.is_dirty());
        assert_eq!(cover.as_pin_ref().source(), poster.cover);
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

        let manga = shots.ui.global::<MangaData>();
        let mut titles = show_manga(shots);

        settle(&shots.pump, FRAME).expect("Manga settles");
        measure(shots, "same manga rows", SAME_ROWS, |_| {
            publish_rows(&manga, &titles);
        });
        titles[1].0.cover = reading_art(200);
        measure(shots, "one manga cover arrives", SAME_ROWS, |_| {
            publish_rows(&manga, &titles);
        });
    });
}
