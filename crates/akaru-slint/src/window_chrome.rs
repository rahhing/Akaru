use slint::{
    ComponentHandle,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{
            dpi::{PhysicalPosition, PhysicalSize},
            event::{ElementState, MouseButton, WindowEvent},
            window::{CursorIcon, ResizeDirection, Window},
        },
    },
};

use crate::{AppWindow, ShellLayout, VideoData};

/// Height of the macOS title bar strip that the app content now extends under.
const MACOS_TITLEBAR_INSET: f32 = 28.0;
/// Width the macOS close, minimise and zoom buttons occupy from the window's left edge.
const MACOS_TITLEBAR_LEADING: f32 = 78.0;

/// On macOS, hides the title bar and draws the app up to the window's top edge.
/// The native traffic lights stay, drawn over the app, and the app's own bars
/// handle dragging. Other platforms already draw their own frame.
pub fn backend(selector: slint::BackendSelector) -> slint::BackendSelector {
    #[cfg(target_os = "macos")]
    {
        use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;

        selector.with_winit_window_attributes_hook(|attributes| {
            attributes
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true)
        })
    }
    #[cfg(not(target_os = "macos"))]
    selector
}

fn set_titlebar_insets(ui: &AppWindow, fullscreen: bool) {
    let (inset, leading) = if cfg!(target_os = "macos") && !fullscreen {
        (MACOS_TITLEBAR_INSET, MACOS_TITLEBAR_LEADING)
    } else {
        (0.0, 0.0)
    };
    let layout = ui.global::<ShellLayout>();

    layout.set_titlebar_inset(inset);
    layout.set_titlebar_leading(leading);
}

pub fn connect(ui: &AppWindow) {
    if cfg!(target_os = "macos") {
        ui.set_native_frame(true);
        ui.set_window_buttons(false);
    }
    set_titlebar_insets(ui, false);

    let weak = ui.as_weak();
    let mut resize = None;

    ui.window().on_winit_window_event(move |window, event| {
        window
            .with_winit_window(|native| {
                match event {
                    WindowEvent::Resized(_) => {
                        if let Some(ui) = weak.upgrade() {
                            let fullscreen = native.fullscreen().is_some();

                            ui.set_is_maximized(native.is_maximized());
                            ui.global::<VideoData>().set_fullscreen(fullscreen);
                            set_titlebar_insets(&ui, fullscreen);
                        }
                    }
                    WindowEvent::CursorMoved { position, .. } if !cfg!(target_os = "macos") => {
                        let before = resize;

                        resize = resize_at(native, *position);

                        if let Some((_, cursor)) = resize {
                            native.set_cursor(cursor);
                            return EventResult::PreventDefault;
                        }
                        if before.is_some() {
                            native.set_cursor(CursorIcon::Default);
                        }
                    }
                    WindowEvent::CursorLeft { .. } => {
                        if resize.take().is_some() {
                            native.set_cursor(CursorIcon::Default);
                        }
                    }
                    WindowEvent::MouseInput {
                        state: ElementState::Pressed,
                        button: MouseButton::Left,
                        ..
                    } if native.fullscreen().is_none() && !native.is_maximized() => {
                        if let Some((direction, _)) = resize
                            && native.drag_resize_window(direction).is_ok()
                        {
                            return EventResult::PreventDefault;
                        }
                    }
                    _ => {}
                }

                EventResult::Propagate
            })
            .unwrap_or(EventResult::Propagate)
    });
}

fn resize_at(
    window: &Window,
    position: PhysicalPosition<f64>,
) -> Option<(ResizeDirection, CursorIcon)> {
    if window.fullscreen().is_some() || window.is_maximized() || !window.is_resizable() {
        return None;
    }

    let direction = edge(position, window.inner_size(), 6.0 * window.scale_factor())?;
    let cursor = match direction {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::NsResize,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::EwResize,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::NwseResize,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::NeswResize,
    };

    Some((direction, cursor))
}

fn edge(
    position: PhysicalPosition<f64>,
    size: PhysicalSize<u32>,
    margin: f64,
) -> Option<ResizeDirection> {
    use ResizeDirection::{East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West};

    let width = f64::from(size.width);
    let height = f64::from(size.height);

    if position.x < 0.0 || position.y < 0.0 || position.x >= width || position.y >= height {
        return None;
    }

    let horizontal = if position.x < margin {
        Some(West)
    } else if position.x >= width - margin {
        Some(East)
    } else {
        None
    };
    let vertical = if position.y < margin {
        Some(North)
    } else if position.y >= height - margin {
        Some(South)
    } else {
        None
    };

    match (vertical, horizontal) {
        (Some(North), Some(West)) => Some(NorthWest),
        (Some(North), Some(East)) => Some(NorthEast),
        (Some(South), Some(West)) => Some(SouthWest),
        (Some(South), Some(East)) => Some(SouthEast),
        (vertical, horizontal) => vertical.or(horizontal),
    }
}

#[cfg(test)]
mod tests {
    use slint::winit_030::winit::{
        dpi::{PhysicalPosition, PhysicalSize},
        window::ResizeDirection,
    };

    use super::edge;

    #[test]
    fn corner_hit_areas_use_the_physical_scaled_margin() {
        let size = PhysicalSize::new(2048, 1280);

        assert_eq!(
            edge(PhysicalPosition::new(8.0, 7.0), size, 12.0),
            Some(ResizeDirection::NorthWest)
        );
        assert_eq!(edge(PhysicalPosition::new(8.0, 7.0), size, 6.0), None);
        assert_eq!(
            edge(PhysicalPosition::new(2047.0, 1279.0), size, 12.0),
            Some(ResizeDirection::SouthEast)
        );
        assert_eq!(
            edge(PhysicalPosition::new(2048.0, 1280.0), size, 12.0),
            None
        );
    }
}
