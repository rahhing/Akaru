use std::{cell::Cell, rc::Rc};

use akaru_player::{PlayerCommand, VideoFit};
use akaru_ui::{AppWindow, PlayerTouch, VideoData};
use slint::ComponentHandle;

use super::PlayerController;

const HURRIED: f64 = 2.0;

#[derive(Default)]
pub(super) struct State {
    speed_before: Cell<Option<f64>>,
}

impl PlayerController {
    pub(super) fn connect_touch(self: &Rc<Self>, ui: &AppWindow) {
        let touch = ui.global::<PlayerTouch>();
        let with = |action: fn(&Self)| {
            let weak = Rc::downgrade(self);

            move || {
                if let Some(controller) = weak.upgrade() {
                    action(&controller);
                }
            }
        };
        let switched = |action: fn(&Self, bool)| {
            let weak = Rc::downgrade(self);

            move |on| {
                if let Some(controller) = weak.upgrade() {
                    action(&controller, on);
                }
            }
        };

        touch.on_toggle_controls(with(Self::toggle_controls));
        touch.on_keep_controls(with(|controller| {
            controller.disturb();
            controller.show_controls();
        }));
        touch.on_list_episodes(with(Self::list_episodes_beside));
        touch.on_hurry(switched(Self::hurry));
        touch.on_fill(switched(Self::fill));
    }

    fn toggle_controls(&self) {
        self.disturb();

        if self.chrome.borrow().visible {
            self.put_controls_away();
        } else {
            self.show_controls();
        }
    }

    fn list_episodes_beside(&self) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        self.shelf.keep_beside(self.has_episodes());
        if self.has_episodes() {
            self.ask_for_shelf();
            self.list_episodes(&ui.global::<VideoData>(), None);
        }
    }

    fn hurry(&self, on: bool) {
        let snapshot = self.session.snapshot();

        if on && !snapshot.paused && self.touch.speed_before.get().is_none() {
            self.touch.speed_before.set(Some(snapshot.speed));
            self.send(PlayerCommand::SetSpeed(HURRIED));
        } else if !on && let Some(speed) = self.touch.speed_before.take() {
            self.send(PlayerCommand::SetSpeed(speed));
        }
    }

    fn fill(&self, on: bool) {
        let fit = if on {
            VideoFit::Fill
        } else {
            VideoFit::default()
        };

        self.ctx.video_fit.set(fit);
        self.send(PlayerCommand::SetVideoFit(fit));
    }
}
