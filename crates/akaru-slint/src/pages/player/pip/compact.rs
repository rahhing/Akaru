use std::{
    cell::Cell,
    rc::{Rc, Weak},
    time::Duration,
};

use slint::{
    ComponentHandle, Timer, TimerMode,
    winit_030::{
        WinitWindowAccessor,
        winit::{
            dpi::{PhysicalPosition, PhysicalSize},
            window::Window,
        },
    },
};

use super::{
    super::{PlayerController, WindowMode},
    transition::{Action, Phase, near},
};
use crate::{AppWindow, VideoData};

const SHARE: f64 = 0.25;
const MIN_WIDTH: f64 = 320.0;
pub(super) const MAX_WIDTH: f64 = 640.0;
const FLOOR: (f64, f64) = (200.0, 112.0);
pub(super) const MARGIN_RIGHT: f64 = 24.0;
pub(super) const MARGIN_BOTTOM: f64 = 72.0;
const DEADLINE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
struct Bounds {
    size: PhysicalSize<u32>,
    position: Option<PhysicalPosition<i32>>,
}

pub(in crate::pages::player) struct Compact {
    mode: Cell<WindowMode>,
    normal: Cell<Option<Bounds>>,
    phase: Cell<Phase>,
    aspect: Cell<f64>,
    last: Cell<PhysicalSize<u32>>,
    #[cfg(target_os = "linux")]
    prepared: Cell<bool>,
    queued: Cell<bool>,
    deadline: Timer,
    controller: Weak<PlayerController>,
}

fn mode(window: &Window) -> WindowMode {
    WindowMode {
        fullscreen: window.fullscreen().is_some(),
        maximized: window.is_maximized(),
    }
}

fn resize(ui: &AppWindow, size: PhysicalSize<u32>) {
    ui.window()
        .set_size(slint::PhysicalSize::new(size.width, size.height));
}

impl Compact {
    pub(in crate::pages::player) fn enter(
        ui: &AppWindow,
        aspect: f64,
        controller: Weak<PlayerController>,
    ) -> Option<Rc<Self>> {
        let saved = ui.window().with_winit_window(mode)?;
        let compact = Rc::new(Self {
            mode: Cell::new(saved),
            normal: Cell::default(),
            phase: Cell::new(Phase::Windowing),
            aspect: Cell::new(aspect),
            last: Cell::default(),
            #[cfg(target_os = "linux")]
            prepared: Cell::default(),
            queued: Cell::default(),
            deadline: Timer::default(),
            controller,
        });

        let data = ui.global::<VideoData>();
        let observer = compact.clone();
        let weak = ui.as_weak();

        data.on_compact_window_changed(move || {
            if observer.queued.replace(true) {
                return;
            }

            let observer = Rc::downgrade(&observer);
            let weak = weak.clone();

            Timer::single_shot(Duration::ZERO, move || {
                if let (Some(compact), Some(ui)) = (observer.upgrade(), weak.upgrade()) {
                    compact.queued.set(false);
                    compact.advance(&ui, false);
                }
            });
        });
        compact.arm(ui);
        if saved.fullscreen {
            ui.window().set_fullscreen(false);
        } else {
            compact.advance(ui, false);
        }

        Some(compact)
    }

    fn arm(self: &Rc<Self>, ui: &AppWindow) {
        let compact = Rc::downgrade(self);
        let weak = ui.as_weak();

        ui.global::<VideoData>().set_window_transition(true);
        self.deadline
            .start(TimerMode::SingleShot, DEADLINE, move || {
                if let (Some(compact), Some(ui)) = (compact.upgrade(), weak.upgrade()) {
                    compact.advance(&ui, true);
                }
            });
    }

    fn advance(self: &Rc<Self>, ui: &AppWindow, expired: bool) {
        let Some((current, size)) = ui
            .window()
            .with_winit_window(|window| (mode(window), window.inner_size()))
        else {
            return;
        };
        let data = ui.global::<VideoData>();

        match self.phase.get().observe(current, size, expired) {
            Action::Wait => {}
            Action::Unmaximize => {
                self.mode.set(WindowMode {
                    maximized: true,
                    ..self.mode.get()
                });
                ui.window().set_maximized(false);
            }
            Action::Shrink => {
                #[cfg(target_os = "linux")]
                if !self.prepared.replace(true)
                    && ui.window().with_winit_window(super::kwin::available) == Some(true)
                    && let Some(controller) = self.controller.upgrade()
                {
                    let weak = Rc::downgrade(self);
                    let window = ui.as_weak();

                    self.phase.set(Phase::Preparing);
                    controller.ctx.spawn(super::kwin::prepare(), move |_| {
                        if let (Some(compact), Some(ui)) = (weak.upgrade(), window.upgrade())
                            && compact.phase.get() == Phase::Preparing
                        {
                            compact.phase.set(Phase::Windowing);
                            compact.advance(&ui, false);
                        }
                    });
                    return;
                }

                let Some((target, position)) = ui.window().with_winit_window(|window| {
                    let monitor = window
                        .current_monitor()
                        .map(|monitor| (monitor.position(), monitor.size()));

                    self.normal.set(Some(Bounds {
                        size,
                        position: window.outer_position().ok(),
                    }));
                    geometry(monitor, window.scale_factor(), self.aspect.get())
                }) else {
                    return;
                };

                self.phase.set(Phase::Shrinking(target));
                data.set_compact_window(true);
                resize(ui, target);
                if let Some(position) = position {
                    ui.window()
                        .set_position(slint::PhysicalPosition::new(position.x, position.y));
                }
                self.advance(ui, false);
            }
            Action::Show => {
                self.phase.set(Phase::Playing);
                self.deadline.stop();
                self.last.set(size);
                data.set_window_transition(false);
                data.set_compact(true);
                if let Some(controller) = self.controller.upgrade() {
                    controller.show_controls();
                }
            }
            Action::Fit => {
                if size.width == 0 || size.height == 0 {
                    return;
                }

                let target = fit(
                    size,
                    self.last.get(),
                    f64::from(ui.window().scale_factor()),
                    self.aspect.get(),
                );

                self.last.set(target);
                if !near(size, target) {
                    resize(ui, target);
                }
            }
            Action::Cancel => {
                if let Some(controller) = self.controller.upgrade() {
                    controller.pip.take();
                    controller
                        .ctx
                        .toast("Picture in picture doesn’t work here.");
                }
                self.exit(ui, None);
            }
            Action::RestoreMode => self.restore(ui, current),
        }
    }

    pub(in crate::pages::player) fn sync(&self, ui: &AppWindow, aspect: f64) {
        if self.aspect.replace(aspect) != aspect && self.phase.get() == Phase::Playing {
            ui.global::<VideoData>().invoke_compact_window_changed();
        }
    }

    pub(in crate::pages::player) fn exit(
        self: &Rc<Self>,
        ui: &AppWindow,
        mode_override: Option<WindowMode>,
    ) {
        let data = ui.global::<VideoData>();

        if let Some(mode) = mode_override {
            self.mode.set(mode);
        }
        data.set_compact(false);
        data.set_compact_window(false);
        self.arm(ui);

        if let Some(normal) = self.normal.get() {
            self.phase.set(Phase::Restoring(normal.size));
            resize(ui, normal.size);
            if let Some(position) = normal.position {
                ui.window()
                    .set_position(slint::PhysicalPosition::new(position.x, position.y));
            }
            self.advance(ui, false);
        } else {
            self.restore(ui, WindowMode::capture(ui));
        }
    }

    fn restore(&self, ui: &AppWindow, current: WindowMode) {
        let target = self.mode.get();

        if target.maximized
            && target.fullscreen
            && !current.maximized
            && self.phase.get() != Phase::Maximizing
        {
            self.phase.set(Phase::Maximizing);
            ui.window().set_maximized(true);
            return;
        }

        self.phase.set(Phase::Done);
        self.deadline.stop();
        target.restore(ui);
        ui.global::<VideoData>().set_window_transition(false);
        ui.global::<VideoData>().on_compact_window_changed(|| {});
    }
}

fn fit(
    size: PhysicalSize<u32>,
    last: PhysicalSize<u32>,
    scale: f64,
    aspect: f64,
) -> PhysicalSize<u32> {
    let aspect = aspect.clamp(0.5, 3.0);
    let from_height = size.width == last.width && size.height != last.height;

    let width = if from_height {
        f64::from(size.height) * aspect
    } else {
        f64::from(size.width)
    };
    let width = width.clamp(FLOOR.0.max(FLOOR.1 * aspect) * scale, MAX_WIDTH * scale);

    PhysicalSize::new(width.round() as u32, (width / aspect).round() as u32)
}

pub(in crate::pages::player) fn geometry(
    monitor: Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>,
    scale: f64,
    aspect: f64,
) -> (PhysicalSize<u32>, Option<PhysicalPosition<i32>>) {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect.clamp(0.5, 3.0)
    } else {
        16.0 / 9.0
    };
    let available = monitor.map_or(1280.0, |(_, size)| f64::from(size.width) / scale);
    let width = (available * SHARE).clamp(MIN_WIDTH, MAX_WIDTH);

    let height = (width / aspect).max(FLOOR.1);
    let size = PhysicalSize::new(
        (width * scale).round() as u32,
        (height * scale).round() as u32,
    );
    let position = monitor.map(|(origin, area)| {
        let right = f64::from(origin.x) + f64::from(area.width) - MARGIN_RIGHT * scale;
        let bottom = f64::from(origin.y) + f64::from(area.height) - MARGIN_BOTTOM * scale;

        PhysicalPosition::new(
            (right - f64::from(size.width))
                .max(f64::from(origin.x))
                .round() as i32,
            (bottom - f64::from(size.height))
                .max(f64::from(origin.y))
                .round() as i32,
        )
    });

    (size, position)
}

#[cfg(test)]
mod tests {
    use slint::winit_030::winit::dpi::{PhysicalPosition, PhysicalSize};

    use super::geometry;

    #[test]
    fn the_mini_player_sits_bottom_right_with_the_video_aspect() {
        let monitor = (PhysicalPosition::new(0, 0), PhysicalSize::new(1920, 1080));

        let (size, position) = geometry(Some(monitor), 1.0, 16.0 / 9.0);

        assert_eq!(size, PhysicalSize::new(480, 270));
        assert_eq!(
            position,
            Some(PhysicalPosition::new(1920 - 24 - 480, 1080 - 72 - 270))
        );
    }

    #[test]
    fn the_mini_player_scales_with_the_monitor_and_its_origin() {
        let monitor = (
            PhysicalPosition::new(-2880, 0),
            PhysicalSize::new(2880, 1800),
        );

        let (size, position) = geometry(Some(monitor), 2.0, 2.39);

        assert_eq!(size, PhysicalSize::new(720, 301));
        assert_eq!(
            position,
            Some(PhysicalPosition::new(-48 - 720, 1800 - 144 - 301))
        );
    }

    #[test]
    fn the_mini_player_survives_unknown_monitors_and_aspects() {
        let (size, position) = geometry(None, f64::NAN, 0.0);

        assert_eq!(size, PhysicalSize::new(320, 180));
        assert_eq!(position, None);
    }
}
