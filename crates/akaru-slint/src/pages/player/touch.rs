use std::{cell::Cell, rc::Rc, time::Duration};

use akaru_player::{PlayerCommand, VideoFit};
use akaru_ui::{AppWindow, LinkData, MenuRow, PlayerTouch, VideoData};
use slint::{ComponentHandle, SharedString};

use super::{PlayerController, SPEED_ROW};
use crate::form;

const HURRIED: f64 = 2.0;
const USUAL: f64 = 1.0;
const SPEEDS: [f64; 7] = [0.5, 0.75, USUAL, 1.25, 1.5, 1.75, 2.0];
const SAME_SPEED: f64 = 0.001;
const WIDEST_REACH: f32 = 0.4;
const LONGEST_REACH: Duration = Duration::from_secs(600);

#[derive(Default)]
pub(super) struct State {
    speed_before: Cell<Option<f64>>,
    #[cfg(mobile)]
    light: crate::mobile::ScreenLight,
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
        #[cfg(mobile)]
        {
            touch.set_dims(true);
            touch.on_hold_light(switched(Self::hold_light));
            touch.on_brighten({
                let weak = Rc::downgrade(self);

                move |by| {
                    if let Some(controller) = weak.upgrade() {
                        controller.brighten(by);
                    }
                }
            });
        }
    }

    #[cfg(mobile)]
    fn brighten(&self, by: f32) {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return;
        };

        if let Some(light) = self.touch.light.change(&ui, by) {
            ui.global::<PlayerTouch>().set_light(light);
        }
    }

    #[cfg(mobile)]
    fn hold_light(&self, on: bool) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            self.touch.light.hold(&ui, on);
        }
    }

    #[cfg(mobile)]
    pub(super) fn give_light_back(&self, ui: &AppWindow) {
        self.touch.light.end(ui);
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

    pub(super) fn measure_reach(&self, duration: Duration) {
        if let Some(ui) = self.ctx.ui.upgrade() {
            ui.global::<PlayerTouch>().set_reach(reach(duration));
        }
    }

    pub(super) fn keeps_the_lock(&self) -> bool {
        let Some(ui) = self.ctx.ui.upgrade() else {
            return false;
        };
        let touch = ui.global::<PlayerTouch>();

        if touch.get_locked() {
            touch.set_asked_to_unlock(touch.get_asked_to_unlock().wrapping_add(1));
        }

        touch.get_locked()
    }

    fn hurry(&self, on: bool) {
        let snapshot = self.session.snapshot();

        if on && !snapshot.paused && self.touch.speed_before.get().is_none() {
            self.touch.speed_before.set(Some(snapshot.speed));
            self.send(PlayerCommand::SetSpeed(snapshot.speed * HURRIED));
        } else if !on && let Some(speed) = self.touch.speed_before.take() {
            self.send(PlayerCommand::SetSpeed(speed));
        }
    }

    pub(super) fn speed_row(&self) -> Option<MenuRow> {
        let offered = form::is_touched(&self.ctx.ui)
            && self.playback.borrow().live.is_none()
            && !self.watches_together();

        offered.then(|| MenuRow {
            key: SPEED_ROW,
            label: "Speed".into(),
            detail: speed_name(self.session.snapshot().speed),
            selected: false,
            heading: false,
        })
    }

    pub(super) fn speed_menu_rows(&self) -> Vec<MenuRow> {
        let current = self.session.snapshot().speed;

        SPEEDS
            .iter()
            .zip(0..)
            .map(|(speed, key)| MenuRow {
                key,
                label: speed_name(*speed),
                detail: if *speed == USUAL {
                    "Normal".into()
                } else {
                    SharedString::new()
                },
                selected: (speed - current).abs() < SAME_SPEED,
                heading: false,
            })
            .collect()
    }

    pub(super) fn pick_speed(&self, key: i32) {
        let chosen = usize::try_from(key)
            .ok()
            .and_then(|index| SPEEDS.get(index));

        if let Some(speed) = chosen {
            self.send(PlayerCommand::SetSpeed(*speed));
        }
    }

    fn watches_together(&self) -> bool {
        self.ctx
            .ui
            .upgrade()
            .is_some_and(|ui| !ui.global::<LinkData>().get_party().is_empty())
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

fn reach(duration: Duration) -> f32 {
    if duration.is_zero() {
        WIDEST_REACH
    } else {
        LONGEST_REACH.div_duration_f32(duration).min(WIDEST_REACH)
    }
}

fn speed_name(speed: f64) -> SharedString {
    slint::format!("{}×", (speed * 100.0).round() / 100.0)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{SPEEDS, WIDEST_REACH, reach, speed_name};

    #[test]
    fn a_swipe_across_a_long_film_stays_fine() {
        let minutes = |minutes: u64| Duration::from_secs(60 * minutes);

        assert_eq!(reach(Duration::ZERO), WIDEST_REACH);
        assert_eq!(reach(minutes(24)), WIDEST_REACH);
        assert!((reach(minutes(100)) - 0.1).abs() < 0.001);
    }

    #[test]
    fn a_speed_is_named_without_needless_digits() {
        let names: Vec<_> = SPEEDS.into_iter().map(speed_name).collect();

        assert_eq!(
            names,
            ["0.5×", "0.75×", "1×", "1.25×", "1.5×", "1.75×", "2×"]
        );
        assert_eq!(speed_name(1.1 + 0.1), "1.2×");
    }
}
