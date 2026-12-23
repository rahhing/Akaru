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

impl DownloadsBadge {
    pub fn show(&self, ctx: &Context, ui: &AppWindow) {
        let profile = ctx.app.active_profile().map(|profile| profile.id);

        if self.watching.borrow().as_ref().map(|(id, _)| id) == profile.as_ref() {
            return;
        }

        let count = Rc::new(Cell::new(0));
        let watching = profile.map(|profile| {
            let live = LiveDownloads::watch(ctx, {
                let count = count.clone();
                let ui = ui.as_weak();

                move |_, before, after| {
                    let next = recounted(count.get(), before.phase, after.phase);

                    if count.replace(next) != next
                        && let Some(ui) = ui.upgrade()
                    {
                        show_count(&ui, next);
                    }
                }
            });

            count.set(live.unfinished());
            (profile, live)
        });

        self.watching.replace(watching);
        show_count(ui, count.get());
    }
}

fn recounted(count: usize, before: DownloadPhase, after: DownloadPhase) -> usize {
    match (before.unfinished(), after.unfinished()) {
        (false, true) => count + 1,
        (true, false) => count.saturating_sub(1),
        _ => count,
    }
}

fn show_count(ui: &AppWindow, count: usize) {
    ui.global::<NavState>()
        .set_downloads(i32::try_from(count).unwrap_or(i32::MAX));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_starting_and_finishing_change_the_number_of_downloads() {
        for (before, after, expected) in [
            (DownloadPhase::Idle, DownloadPhase::Queued, 3),
            (DownloadPhase::Queued, DownloadPhase::Running, 2),
            (DownloadPhase::Running, DownloadPhase::Running, 2),
            (DownloadPhase::Running, DownloadPhase::Done, 1),
            (DownloadPhase::Running, DownloadPhase::Failed, 1),
            (DownloadPhase::Running, DownloadPhase::Paused, 1),
            (DownloadPhase::Paused, DownloadPhase::Queued, 3),
            (DownloadPhase::Queued, DownloadPhase::Idle, 1),
        ] {
            assert_eq!(recounted(2, before, after), expected);
        }
    }
}
