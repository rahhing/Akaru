use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use akaru_app::ProfileId;
use slint::ComponentHandle;

use crate::{
    AppWindow, DownloadPhase, NavState,
    pages::{Context, downloads::live::LiveDownloads},
};

#[derive(Default)]
pub(crate) struct DownloadsBadge {
    watching: RefCell<Option<(ProfileId, Rc<LiveDownloads>)>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Count {
    unfinished: usize,
    running: usize,
}

impl DownloadsBadge {
    pub fn show(&self, ctx: &Rc<Context>, ui: &AppWindow) {
        let profile = ctx.app.active_profile().map(|profile| profile.id);

        if self.watching.borrow().as_ref().map(|(id, _)| id) == profile.as_ref() {
            return;
        }

        let count = Rc::new(Cell::new(Count::default()));
        let watching = profile.map(|profile| {
            let live = LiveDownloads::watch(ctx, {
                let count = count.clone();
                let ctx = Rc::downgrade(ctx);

                move |_, before, after| {
                    let next = count.get().changed(before.phase, after.phase);

                    if count.replace(next) != next
                        && let Some(ctx) = ctx.upgrade()
                        && let Some(ui) = ctx.ui.upgrade()
                    {
                        next.show(&ctx, &ui);
                    }
                }
            });

            count.set(live.count());
            (profile, live)
        });

        self.watching.replace(watching);
        count.get().show(ctx, ui);
    }
}

impl Count {
    pub(super) fn of(phases: impl Iterator<Item = DownloadPhase>) -> Self {
        phases.fold(Self::default(), |count, phase| {
            count.changed(DownloadPhase::Idle, phase)
        })
    }

    fn changed(self, before: DownloadPhase, after: DownloadPhase) -> Self {
        let runs = |phase| phase == DownloadPhase::Running;

        Self {
            unfinished: recounted(self.unfinished, before.unfinished(), after.unfinished()),
            running: recounted(self.running, runs(before), runs(after)),
        }
    }

    fn show(self, ctx: &Context, ui: &AppWindow) {
        ctx.power.downloads(self.running > 0);
        ui.global::<NavState>()
            .set_downloads(i32::try_from(self.unfinished).unwrap_or(i32::MAX));
    }
}

fn recounted(count: usize, before: bool, after: bool) -> usize {
    match (before, after) {
        (false, true) => count + 1,
        (true, false) => count.saturating_sub(1),
        _ => count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_starting_and_finishing_change_the_number_of_downloads() {
        let two = Count {
            unfinished: 2,
            running: 1,
        };

        for (before, after, unfinished, running) in [
            (DownloadPhase::Idle, DownloadPhase::Queued, 3, 1),
            (DownloadPhase::Queued, DownloadPhase::Running, 2, 2),
            (DownloadPhase::Running, DownloadPhase::Running, 2, 1),
            (DownloadPhase::Running, DownloadPhase::Done, 1, 0),
            (DownloadPhase::Running, DownloadPhase::Failed, 1, 0),
            (DownloadPhase::Running, DownloadPhase::Paused, 1, 0),
            (DownloadPhase::Paused, DownloadPhase::Queued, 3, 1),
            (DownloadPhase::Queued, DownloadPhase::Idle, 1, 1),
        ] {
            let expected = Count {
                unfinished,
                running,
            };

            assert_eq!(two.changed(before, after), expected);
        }
    }

    #[test]
    fn a_count_begins_with_the_downloads_there_are() {
        let count = Count::of(
            [
                DownloadPhase::Done,
                DownloadPhase::Queued,
                DownloadPhase::Running,
                DownloadPhase::Paused,
            ]
            .into_iter(),
        );

        assert_eq!(
            count,
            Count {
                unfinished: 2,
                running: 1,
            }
        );
    }
}
