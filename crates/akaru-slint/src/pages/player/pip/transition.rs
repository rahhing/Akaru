use slint::winit_030::winit::dpi::PhysicalSize;

use super::super::WindowMode;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Phase {
    Windowing,
    Unmaximizing,
    #[cfg(target_os = "linux")]
    Preparing,
    Shrinking(PhysicalSize<u32>),
    Playing,
    Restoring(PhysicalSize<u32>),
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
            Self::Restoring(target) if near(size, target) || expired => Action::RestoreMode,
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
            Phase::Windowing.observe(NORMAL, LARGE, false),
            Action::Shrink
        );
        assert_eq!(
            Phase::Windowing.observe(MAXIMIZED, LARGE, false),
            Action::Unmaximize
        );
        assert_eq!(Phase::Windowing.observe(FULL, LARGE, false), Action::Wait);
        assert_eq!(Phase::Windowing.observe(FULL, LARGE, true), Action::Cancel);
        assert_eq!(
            Phase::Windowing.observe(MAXIMIZED, LARGE, true),
            Action::Cancel
        );
    }

    #[test]
    fn maximization_revealed_after_fullscreen_is_cleared_once() {
        assert_eq!(
            Phase::Windowing.observe(MAXIMIZED, LARGE, false),
            Action::Unmaximize
        );
        assert_eq!(
            Phase::Unmaximizing.observe(MAXIMIZED, LARGE, false),
            Action::Wait
        );
        assert_eq!(
            Phase::Unmaximizing.observe(NORMAL, LARGE, false),
            Action::Shrink
        );
        assert_eq!(
            Phase::Unmaximizing.observe(MAXIMIZED, LARGE, true),
            Action::Cancel
        );
    }

    #[test]
    fn late_or_refused_resizes_never_show_small_controls_at_full_size() {
        let entering = Phase::Shrinking(SMALL);

        assert_eq!(entering.observe(NORMAL, LARGE, false), Action::Wait);
        assert_eq!(entering.observe(NORMAL, LARGE, true), Action::Cancel);
        assert_eq!(entering.observe(FULL, SMALL, true), Action::Cancel);
        assert_eq!(entering.observe(NORMAL, SMALL, true), Action::Show);
    }

    #[test]
    fn leaving_mid_resize_ignores_the_late_small_size_and_restores_in_order() {
        let leaving = Phase::Restoring(LARGE);

        assert_eq!(leaving.observe(NORMAL, SMALL, false), Action::Wait);
        assert_eq!(leaving.observe(NORMAL, LARGE, false), Action::RestoreMode);
        assert_eq!(leaving.observe(NORMAL, SMALL, true), Action::RestoreMode);
        assert_eq!(
            Phase::Maximizing.observe(NORMAL, LARGE, false),
            Action::Wait
        );
        assert_eq!(
            Phase::Maximizing.observe(MAXIMIZED, LARGE, false),
            Action::RestoreMode
        );
        assert_eq!(
            Phase::Maximizing.observe(NORMAL, LARGE, true),
            Action::RestoreMode
        );
    }
}
