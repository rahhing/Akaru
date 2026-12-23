use std::{cell::RefCell, fmt, path::PathBuf, thread};

use slint::ComponentHandle;

use super::{super::super::FRAME, SIZE, Shots, settle, window};
use crate::{Motion, ShellLayout};

const PICTURES_OF_A_CUT: usize = 6;
const SIDE_BY_SIDE: usize = 4;

thread_local! {
    static CHANGES: RefCell<Option<Vec<Change>>> = const { RefCell::new(None) };
}

pub(super) type Fixture = (&'static str, fn(&Shots));

struct Change {
    state: String,
    measured: bool,
    pictures: Option<usize>,
}

impl fmt::Display for Change {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.pictures {
            Some(pictures) => write!(formatter, "{} took {pictures} pictures", self.state),
            None => write!(formatter, "{} never came to rest", self.state),
        }
    }
}

fn reduce(shots: &Shots) {
    shots.ui.global::<Motion>().set_live(true);
    shots.ui.global::<ShellLayout>().set_reduced_motion(true);
    settle(&shots.pump, FRAME);
}

pub(super) fn sees(shots: &Shots, state: &str) -> bool {
    let watching = CHANGES.with_borrow(Option::is_some);

    if watching {
        let motion = shots.ui.global::<Motion>();

        if std::env::var_os("AKARU_IDLE_TRACE").is_some() {
            println!("{state}");
        }

        let measured = motion.get_live() && !motion.get_on();
        let pictures = settle(&shots.pump, FRAME).map(|(_, work)| work.redraws);

        CHANGES.with_borrow_mut(|changes| {
            changes.get_or_insert_default().push(Change {
                state: state.to_owned(),
                measured,
                pictures,
            });
        });
        reduce(shots);
    }

    watching
}

fn moving(fixture: fn(&Shots)) -> Vec<Change> {
    let (pump, ui, _context) = window(SIZE);

    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size: SIZE,
    };

    reduce(&shots);
    CHANGES.set(Some(Vec::new()));
    fixture(&shots);

    let changes = CHANGES.take().unwrap_or_default();

    let measured = changes.iter().filter(|change| change.measured).count();

    assert!(
        measured * 4 >= changes.len(),
        "{measured} of {} states kept reduced motion",
        changes.len()
    );

    changes
        .into_iter()
        .filter(|change| {
            change.measured
                && change
                    .pictures
                    .is_none_or(|pictures| pictures > PICTURES_OF_A_CUT)
        })
        .collect()
}

pub(super) fn change_at_once(fixtures: &[Fixture]) {
    let mut found = Vec::new();

    for some in fixtures.chunks(SIDE_BY_SIDE) {
        thread::scope(|scope| {
            let running = some
                .iter()
                .map(|&(name, fixture)| (name, scope.spawn(move || moving(fixture))))
                .collect::<Vec<_>>();

            for (name, thread) in running {
                match thread.join() {
                    Ok(changes) => {
                        found.extend(changes.iter().map(|change| format!("{name}: {change}")));
                    }
                    Err(_) => found.push(format!("{name} did not finish")),
                }
            }
        });
    }

    assert!(
        found.is_empty(),
        "these states move although motion is reduced:\n{}",
        found.join("\n")
    );
}
