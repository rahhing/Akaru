//! The mini player: the app window itself shrinks into a small, borderless,
//! always-on-top video window in the corner of the current monitor.
//!
//! mpv allows one render context per player and it lives in the app window,
//! so turning that window into the mini player keeps video on the same
//! zero-copy path instead of copying frames into a second window.

use slint::{
    ComponentHandle,
    winit_030::{
        WinitWindowAccessor,
        winit::{
            dpi::{PhysicalPosition, PhysicalSize},
            window::WindowLevel,
        },
    },
};

use crate::{AppWindow, VideoData};

/// Mini player width as a share of the monitor, in logical pixels bounds.
const SHARE: f64 = 0.25;
const MIN_WIDTH: f64 = 320.0;
const MAX_WIDTH: f64 = 640.0;
/// Must match the compact `min-width`/`min-height` in `app.slint`.
const FLOOR: (f64, f64) = (200.0, 112.0);
/// Distance from the monitor's right edge.
const MARGIN_RIGHT: f64 = 24.0;
/// Distance from the monitor's bottom edge, clearing a taskbar or dock.
const MARGIN_BOTTOM: f64 = 72.0;

pub(in crate::pages::player) struct Compact {
    size: PhysicalSize<u32>,
    position: Option<PhysicalPosition<i32>>,
    maximized: bool,
    fullscreen: bool,
}

impl Compact {
    pub(in crate::pages::player) fn enter(ui: &AppWindow, aspect: f64) -> Option<Self> {
        let data = ui.global::<VideoData>();
        let fullscreen = ui.window().is_fullscreen();

        if fullscreen {
            ui.window().set_fullscreen(false);
            data.set_fullscreen(false);
        }

        let compact = ui.window().with_winit_window(|window| {
            let saved = Self {
                size: window.inner_size(),
                position: window.outer_position().ok(),
                maximized: window.is_maximized(),
                fullscreen,
            };
            let scale = window.scale_factor();
            let monitor = window
                .current_monitor()
                .map(|monitor| (monitor.position(), monitor.size()));
            let (size, position) = geometry(monitor, scale, aspect);

            if saved.maximized {
                window.set_maximized(false);
            }
            window.set_min_inner_size(Some(PhysicalSize::new(
                (FLOOR.0 * scale).round() as u32,
                (FLOOR.1 * scale).round() as u32,
            )));
            window.set_window_level(WindowLevel::AlwaysOnTop);
            let _ = window.request_inner_size(size);
            if let Some(position) = position {
                window.set_outer_position(position);
            }

            saved
        });

        if compact.is_some() {
            data.set_compact(true);
            data.set_menu(crate::VideoMenuKind::None);
        } else if fullscreen {
            ui.window().set_fullscreen(true);
            data.set_fullscreen(true);
        }

        compact
    }

    pub(in crate::pages::player) fn exit(self, ui: &AppWindow) {
        let data = ui.global::<VideoData>();

        data.set_compact(false);
        ui.window().with_winit_window(|window| {
            window.set_window_level(WindowLevel::Normal);
            let _ = window.request_inner_size(self.size);
            if let Some(position) = self.position {
                window.set_outer_position(position);
            }
            if self.maximized {
                window.set_maximized(true);
            }
        });

        if self.fullscreen {
            ui.window().set_fullscreen(true);
            data.set_fullscreen(true);
        }
    }
}

/// The mini player's size, keeping the video's aspect ratio, and its
/// bottom-right position on `monitor` (origin and size, physical pixels).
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
