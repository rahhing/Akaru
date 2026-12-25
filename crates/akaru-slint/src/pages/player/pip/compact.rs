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
            dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
            monitor::MonitorHandle,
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
    size: LogicalSize<f64>,
    position: Option<PhysicalPosition<i32>>,
}

pub(in crate::pages::player) struct Compact {
    mode: Cell<WindowMode>,
    normal: Cell<Option<Bounds>>,
    phase: Cell<Phase>,
    aspect: Cell<f64>,
    last: Cell<PhysicalSize<u32>>,
    queued: Cell<bool>,
    deadline: Timer,
    controller: Weak<PlayerController>,
}

type Area = (PhysicalPosition<i32>, PhysicalSize<u32>);

fn work_area(monitor: MonitorHandle) -> Area {
    #[cfg(target_os = "windows")]
    {
        use slint::winit_030::winit::platform::windows::MonitorHandleExtWindows;
        use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};

        let handle = HMONITOR(monitor.hmonitor() as _);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };

        if unsafe { GetMonitorInfoW(handle, &mut info) }.as_bool() {
            let rect = info.rcWork;

            return (
                PhysicalPosition::new(rect.left, rect.top),
                PhysicalSize::new(
                    rect.right.abs_diff(rect.left),
                    rect.bottom.abs_diff(rect.top),
                ),
            );
        }
    }

    (monitor.position(), monitor.size())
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

    fn prepare(self: &Rc<Self>, ui: &AppWindow) {
        #[cfg(target_os = "linux")]
        if ui.window().with_winit_window(super::kwin::available) == Some(true)
            && let Some(controller) = self.controller.upgrade()
        {
            let weak = Rc::downgrade(self);
            let window = ui.as_weak();

            self.phase.set(Phase::Preparing);
            self.arm(ui);
            controller.ctx.spawn(super::kwin::prepare(), move |_| {
                if let (Some(compact), Some(ui)) = (weak.upgrade(), window.upgrade())
                    && compact.phase.get() == Phase::Preparing
                {
                    compact.shrink(&ui);
                }
            });
            return;
        }

        self.shrink(ui);
    }

    fn shrink(self: &Rc<Self>, ui: &AppWindow) {
        let Some((target, position)) = ui.window().with_winit_window(|window| {
            let monitor = window.current_monitor().map(work_area);
            let normal = Bounds {
                size: window.inner_size().to_logical(window.scale_factor()),
                position: window.outer_position().ok(),
            };

            self.normal.set(Some(normal));
            window.set_min_inner_size(Some(LogicalSize::new(FLOOR.0, FLOOR.1)));
            geometry(monitor, window.scale_factor(), self.aspect.get())
        }) else {
            return;
        };

        self.phase.set(Phase::Shrinking(target));
        self.arm(ui);
        ui.global::<VideoData>().set_compact_window(true);
        resize(ui, target);
        if let Some(position) = position {
            ui.window()
                .set_position(slint::PhysicalPosition::new(position.x, position.y));
        }
        self.advance(ui, false);
    }

    fn constrain(&self, ui: &AppWindow) {
        let aspect = self.aspect.get().clamp(0.5, 3.0);

        ui.window().with_winit_window(|window| {
            window.set_max_inner_size(Some(LogicalSize::new(MAX_WIDTH, MAX_WIDTH / aspect)));
        });
    }

    fn advance(self: &Rc<Self>, ui: &AppWindow, expired: bool) {
        let Some(current) = ui.window().with_winit_window(mode) else {
            return;
        };
        let drawn = ui.window().size();
        let size = PhysicalSize::new(drawn.width, drawn.height);
        let scale = f64::from(ui.window().scale_factor());
        let data = ui.global::<VideoData>();

        match self.phase.get().observe(current, size, scale, expired) {
            Action::Wait => {}
            Action::Unmaximize => {
                self.phase.set(Phase::Unmaximizing);
                self.mode.set(WindowMode {
                    maximized: true,
                    ..self.mode.get()
                });
                ui.window().set_maximized(false);
            }
            Action::Shrink => self.prepare(ui),
            Action::Show => {
                self.phase.set(Phase::Playing);
                self.deadline.stop();
                self.last.set(size);
                data.set_window_transition(false);
                data.set_compact(true);

                let weak = Rc::downgrade(self);
                let window = ui.as_weak();

                Timer::single_shot(Duration::ZERO, move || {
                    if let (Some(compact), Some(ui)) = (weak.upgrade(), window.upgrade())
                        && compact.phase.get() == Phase::Playing
                    {
                        compact.constrain(&ui);
                    }
                });
                if let Some(controller) = self.controller.upgrade() {
                    controller.show_controls();
                }
            }
            Action::Fit => {
                if size.width == 0 || size.height == 0 {
                    return;
                }

                let target = fit(size, self.last.get(), scale, self.aspect.get());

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
            self.constrain(ui);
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
        data.set_pointer_on_controls(false);
        data.set_compact_window(false);
        self.arm(ui);

        if let Some(normal) = self.normal.get() {
            self.phase.set(Phase::Restoring(normal.size));
            ui.window().with_winit_window(|window| {
                window.set_max_inner_size(None::<LogicalSize<f64>>);
            });
            resize(
                ui,
                normal
                    .size
                    .to_physical(f64::from(ui.window().scale_factor())),
            );
            if let Some(position) = normal.position {
                ui.window()
                    .set_position(slint::PhysicalPosition::new(position.x, position.y));
            }
            ui.window().request_redraw();
        } else {
            self.restore(ui, WindowMode::capture(ui));
        }
    }

    fn restore(self: &Rc<Self>, ui: &AppWindow, current: WindowMode) {
        let target = self.mode.get();

        if target.maximized
            && target.fullscreen
            && !current.maximized
            && self.phase.get() != Phase::Maximizing
        {
            self.phase.set(Phase::Maximizing);
            self.arm(ui);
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
    monitor: Option<Area>,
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

    let limit = monitor.map_or(MAX_WIDTH, |(_, size)| {
        let height = f64::from(size.height) / scale - MARGIN_BOTTOM;

        (height * aspect)
            .min(available - MARGIN_RIGHT)
            .min(MAX_WIDTH)
    });
    let width = (available * SHARE)
        .max(MIN_WIDTH)
        .min(limit)
        .max(FLOOR.0.max(FLOOR.1 * aspect));
    let height = width / aspect;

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

    use super::{fit, geometry};

    #[test]
    fn edges_corners_and_new_episodes_keep_the_shape_and_bounds() {
        let last = PhysicalSize::new(480, 270);
        let size = |width, height| fit(PhysicalSize::new(width, height), last, 1.0, 16.0 / 9.0);

        assert_eq!(size(320, 270), PhysicalSize::new(320, 180));
        assert_eq!(size(480, 180), PhysicalSize::new(320, 180));
        assert_eq!(size(900, 510), PhysicalSize::new(640, 360));
        assert_eq!(size(100, 50), PhysicalSize::new(200, 113));
        assert_eq!(fit(last, last, 1.0, 4.0 / 3.0), PhysicalSize::new(480, 360));
    }

    #[test]
    fn tall_videos_fit_the_available_height_and_fractional_scaling_rounds_once() {
        let monitor = (PhysicalPosition::new(0, 0), PhysicalSize::new(3840, 2160));

        let (size, position) = geometry(Some(monitor), 1.5, 16.0 / 9.0);

        assert_eq!(size, PhysicalSize::new(960, 540));
        assert_eq!(position, Some(PhysicalPosition::new(2844, 1512)));

        let smaller = (PhysicalPosition::new(0, 0), PhysicalSize::new(1920, 800));

        let (size, position) = geometry(Some(smaller), 1.0, 0.5);

        assert_eq!(size, PhysicalSize::new(364, 728));
        assert_eq!(position, Some(PhysicalPosition::new(1532, 0)));
    }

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
