use slint::winit_030::winit::dpi::{LogicalSize, PhysicalSize};

use super::super::WindowMode;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Phase {
    Windowing,
    Unmaximizing,
    #[cfg(target_os = "linux")]
    Preparing,
    Shrinking(PhysicalSize<u32>),
    Playing,
    Restoring(LogicalSize<f64>),
    Maximizing,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Wait,
    Unmaximize,
    Shrink,
    Show,
    Fit,
    RestoreMode,
    Cancel,
}

impl Phase {
    pub(super) fn observe(
        self,
        mode: WindowMode,
        size: PhysicalSize<u32>,
        scale: f64,
        expired: bool,
    ) -> Action {
        match self {
            Self::Windowing | Self::Unmaximizing if !mode.fullscreen && !mode.maximized => {
                Action::Shrink
            }
            #[cfg(target_os = "linux")]
            Self::Preparing if expired => Action::Cancel,
            Self::Windowing | Self::Unmaximizing if expired => Action::Cancel,
            Self::Windowing if !mode.fullscreen => Action::Unmaximize,
            Self::Shrinking(target)
                if !mode.fullscreen && !mode.maximized && near(size, target) =>
            {
                Action::Show
            }
            Self::Shrinking(_) if expired => Action::Cancel,
            Self::Playing if !mode.fullscreen && !mode.maximized => Action::Fit,
            Self::Playing => Action::Cancel,
            Self::Restoring(target) if near(size, target.to_physical(scale)) || expired => {
                Action::RestoreMode
            }
            Self::Maximizing if mode.maximized || expired => Action::RestoreMode,
            _ => Action::Wait,
        }
    }
}

pub(super) fn near(size: PhysicalSize<u32>, target: PhysicalSize<u32>) -> bool {
    size.width.abs_diff(target.width) <= 1 && size.height.abs_diff(target.height) <= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: WindowMode = WindowMode {
        fullscreen: false,
        maximized: false,
    };
    const MAXIMIZED: WindowMode = WindowMode {
        maximized: true,
        ..NORMAL
    };
    const FULL: WindowMode = WindowMode {
        fullscreen: true,
        ..NORMAL
    };
    const LARGE: PhysicalSize<u32> = PhysicalSize::new(1920, 1080);
    const SMALL: PhysicalSize<u32> = PhysicalSize::new(480, 270);

    #[test]
    fn only_a_normal_window_can_shrink() {
        assert_eq!(
            Phase::Windowing.observe(NORMAL, LARGE, 1.0, false),
            Action::Shrink
        );
        assert_eq!(
            Phase::Windowing.observe(MAXIMIZED, LARGE, 1.0, false),
            Action::Unmaximize
        );
        assert_eq!(
            Phase::Windowing.observe(FULL, LARGE, 1.0, false),
            Action::Wait
        );
        assert_eq!(
            Phase::Windowing.observe(FULL, LARGE, 1.0, true),
            Action::Cancel
        );
        assert_eq!(
            Phase::Windowing.observe(MAXIMIZED, LARGE, 1.0, true),
            Action::Cancel
        );
    }

    #[test]
    fn maximization_revealed_after_fullscreen_is_cleared_once() {
        assert_eq!(
            Phase::Windowing.observe(MAXIMIZED, LARGE, 1.0, false),
            Action::Unmaximize
        );
        assert_eq!(
            Phase::Unmaximizing.observe(MAXIMIZED, LARGE, 1.0, false),
            Action::Wait
        );
        assert_eq!(
            Phase::Unmaximizing.observe(NORMAL, LARGE, 1.0, false),
            Action::Shrink
        );
        assert_eq!(
            Phase::Unmaximizing.observe(MAXIMIZED, LARGE, 1.0, true),
            Action::Cancel
        );
    }

    #[test]
    fn late_or_refused_resizes_never_show_small_controls_at_full_size() {
        let entering = Phase::Shrinking(SMALL);

        assert_eq!(entering.observe(NORMAL, LARGE, 1.0, false), Action::Wait);
        assert_eq!(entering.observe(NORMAL, LARGE, 1.0, true), Action::Cancel);
        assert_eq!(entering.observe(FULL, SMALL, 1.0, true), Action::Cancel);
        assert_eq!(entering.observe(NORMAL, SMALL, 1.0, true), Action::Show);
    }

    #[test]
    fn restoring_after_a_move_uses_the_scale_of_the_current_screen() {
        let saved = PhysicalSize::new(1740u32, 1080).to_logical(1.5);
        let original = PhysicalSize::new(1740, 1080);
        let other = PhysicalSize::new(1160, 720);

        let leaving = Phase::Restoring(saved);

        assert_eq!(leaving.observe(NORMAL, original, 1.0, false), Action::Wait);
        assert_eq!(
            leaving.observe(NORMAL, other, 1.0, false),
            Action::RestoreMode
        );
        assert_eq!(
            leaving.observe(NORMAL, original, 1.5, false),
            Action::RestoreMode
        );
    }

    #[test]
    fn leaving_mid_resize_ignores_the_late_small_size_and_restores_in_order() {
        let leaving = Phase::Restoring(LARGE.to_logical(1.0));

        assert_eq!(leaving.observe(NORMAL, SMALL, 1.0, false), Action::Wait);
        assert_eq!(
            leaving.observe(NORMAL, LARGE, 1.0, false),
            Action::RestoreMode
        );
        assert_eq!(
            leaving.observe(NORMAL, SMALL, 1.0, true),
            Action::RestoreMode
        );
        assert_eq!(
            Phase::Maximizing.observe(NORMAL, LARGE, 1.0, false),
            Action::Wait
        );
        assert_eq!(
            Phase::Maximizing.observe(MAXIMIZED, LARGE, 1.0, false),
            Action::RestoreMode
        );
        assert_eq!(
            Phase::Maximizing.observe(NORMAL, LARGE, 1.0, true),
            Action::RestoreMode
        );
    }
}
