use std::ops::ControlFlow;

use slint::{
    ComponentHandle, LogicalPosition,
    platform::{PointerEventButton, WindowEvent},
    private_unstable_api::re_exports::{
        AccessibleStringProperty, ItemRc, LogicalRect, WindowInner,
    },
};

use super::super::Pump;
use crate::AppWindow;

fn frame(item: &ItemRc) -> LogicalRect {
    let geometry = item.geometry();

    LogicalRect::new(item.map_to_window(geometry.origin), geometry.size)
}

fn has_label(item: &ItemRc, label: &str) -> bool {
    item.accessible_string_property(AccessibleStringProperty::Label)
        .is_some_and(|text| text == label)
}

pub(super) fn all_labelled(ui: &AppWindow, label: &str) -> Vec<LogicalRect> {
    let mut found = Vec::new();

    if let Some(root) = WindowInner::from_pub(ui.window()).window_item_rc() {
        root.visit_descendants(|item| {
            if has_label(item, label) && item.is_visible() {
                found.push(frame(item));
            }
            ControlFlow::<()>::Continue(())
        });
    }

    found
}

pub(super) fn labelled(ui: &AppWindow, label: &str) -> LogicalRect {
    all_labelled(ui, label)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("nothing on screen is labelled {label:?}"))
}

pub(super) fn middle(area: LogicalRect) -> LogicalPosition {
    let centre = area.center();

    LogicalPosition::new(centre.x, centre.y)
}

pub(super) fn click(pump: &Pump, ui: &AppWindow, position: LogicalPosition) {
    let button = PointerEventButton::Left;

    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(event);
        pump.step();
    }
}

pub(super) fn click_labelled(pump: &Pump, ui: &AppWindow, label: &str) {
    click(pump, ui, middle(labelled(ui, label)));
}
