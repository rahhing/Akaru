use std::{cell::RefCell, rc::Rc};

use slint::{
    ComponentHandle,
    platform::WindowEvent as KeyEvent,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{
            dpi::{PhysicalPosition, PhysicalSize},
            event::{ElementState, MouseButton, TouchPhase, WindowEvent},
            window::{CursorIcon, ResizeDirection, Window},
        },
    },
};

use crate::{
    AppWindow, FocusState, Motion, ShellLayout, VideoData,
    bench::Frames,
    form,
    keys::{MOUSE_BACK, MOUSE_FORWARD},
};

const MACOS_TITLEBAR_INSET: f32 = 28.0;
const MACOS_TITLEBAR_LEADING: f32 = 78.0;
const UNSEEN_AFTER: u8 = 2;

#[derive(Default)]
struct Sight {
    occluded: bool,
    collapsed: bool,
    undrawn_moves: u8,
}

impl Sight {
    fn moved(&mut self) {
        self.undrawn_moves = self.undrawn_moves.saturating_add(1);
    }

    fn follow(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::Occluded(occluded) => {
                self.occluded = *occluded;
                self.undrawn_moves = 0;
            }
            WindowEvent::Resized(size) => self.collapsed = size.width == 0 || size.height == 0,
            WindowEvent::RedrawRequested => self.undrawn_moves = 0,
            _ => {}
        }
    }

    fn seen(&self) -> bool {
        !self.occluded && !self.collapsed && self.undrawn_moves < UNSEEN_AFTER
    }
}

#[cfg(not(mobile))]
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

pub fn connect(ui: &AppWindow, frames: Rc<Frames>) {
    if cfg!(target_os = "macos") {
        ui.set_native_frame(true);
        ui.set_window_buttons(false);
    }
    set_titlebar_insets(ui, false);

    let sight = Rc::new(RefCell::new(Sight::default()));
    let weak = ui.as_weak();
    let moves = sight.clone();

    ui.global::<Motion>().on_moved_unattended(move || {
        let mut sight = moves.borrow_mut();

        sight.moved();

        if let Some(ui) = weak.upgrade() {
            form::show_seen(&ui, sight.seen());
        }
    });

    let weak = ui.as_weak();
    let mut resize = None;

    ui.window().on_winit_window_event(move |window, event| {
        if matches!(event, WindowEvent::RedrawRequested) {
            frames.next();
        }

        if let WindowEvent::MouseInput { state, button, .. } = event
            && let Some(ui) = weak.upgrade()
            && history_button(&ui, *button, *state)
        {
            return EventResult::PreventDefault;
        }

        if begins_to_point(event)
            && let Some(ui) = weak.upgrade()
        {
            ui.global::<FocusState>().set_visible(false);
        }

        window
            .with_winit_window(|native| {
                sight.borrow_mut().follow(event);

                let seen = sight.borrow().seen();

                if let Some(ui) = weak.upgrade() {
                    form::show_seen(&ui, seen);

                    let data = ui.global::<VideoData>();

                    if (matches!(
                        event,
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
                    ) && data.get_compact())
                        || (matches!(event, WindowEvent::RedrawRequested)
                            && data.get_window_transition())
                    {
                        data.invoke_compact_window_changed();
                    }
                }

                match event {
                    WindowEvent::Resized(_) if !cfg!(mobile) => {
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
                    WindowEvent::KeyboardInput { event, .. }
                        if event.state == ElementState::Pressed =>
                    {
                        if let Some(ui) = weak.upgrade() {
                            ui.global::<FocusState>().invoke_recover();
                        }
                    }
                    _ => {}
                }

                EventResult::Propagate
            })
            .unwrap_or(EventResult::Propagate)
    });
}

fn begins_to_point(event: &WindowEvent) -> bool {
    match event {
        WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,
        WindowEvent::Touch(touch) => touch.phase == TouchPhase::Started,
        _ => false,
    }
}

pub fn history_button(ui: &AppWindow, button: MouseButton, state: ElementState) -> bool {
    let text = match button {
        MouseButton::Back => MOUSE_BACK,
        MouseButton::Forward => MOUSE_FORWARD,
        _ => return false,
    };
    let event = match state {
        ElementState::Pressed => {
            ui.global::<FocusState>().invoke_recover();
            KeyEvent::KeyPressed { text: text.into() }
        }
        ElementState::Released => KeyEvent::KeyReleased { text: text.into() },
    };

    ui.window().dispatch_event(event);
    true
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
        event::WindowEvent,
        window::ResizeDirection,
    };

    use super::{Sight, edge};

    #[test]
    fn a_window_nobody_draws_counts_as_unseen_until_it_is_drawn_again() {
        let mut sight = Sight::default();

        sight.moved();

        assert!(sight.seen());

        sight.moved();

        assert!(!sight.seen());

        sight.follow(&WindowEvent::RedrawRequested);

        assert!(sight.seen());
    }

    #[test]
    fn a_covered_window_is_unseen_even_when_it_still_draws() {
        let mut sight = Sight::default();

        sight.follow(&WindowEvent::Occluded(true));
        sight.follow(&WindowEvent::RedrawRequested);

        assert!(!sight.seen());

        sight.follow(&WindowEvent::Occluded(false));

        assert!(sight.seen());
    }

    #[test]
    fn a_window_minimised_to_nothing_is_unseen() {
        let mut sight = Sight::default();

        sight.follow(&WindowEvent::Resized(PhysicalSize::new(0, 0)));

        assert!(!sight.seen());

        sight.follow(&WindowEvent::Resized(PhysicalSize::new(1440, 900)));

        assert!(sight.seen());
    }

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
