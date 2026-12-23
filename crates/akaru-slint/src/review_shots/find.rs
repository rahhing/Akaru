use std::ops::ControlFlow;

use i_slint_core::graphics::euclid::{Point2D, Rect, Size2D};
use slint::{
    ComponentHandle, LogicalPosition, SharedString,
    platform::{PointerEventButton, WindowEvent},
    private_unstable_api::re_exports::{
        AccessibleStringProperty, ItemRc, LogicalRect, WindowInner,
    },
};

use super::super::Pump;
use crate::{AppWindow, ShellLayout};

fn frame(item: &ItemRc) -> LogicalRect {
    let geometry = item.geometry();

    LogicalRect::new(item.map_to_window(geometry.origin), geometry.size)
}

fn label_of(item: &ItemRc) -> SharedString {
    item.accessible_string_property(AccessibleStringProperty::Label)
        .unwrap_or_default()
}

fn first(found: Vec<LogicalRect>, label: &str) -> LogicalRect {
    found
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("nothing on screen is labelled {label:?}"))
}

fn matching(ui: &AppWindow, wanted: impl Fn(&ItemRc) -> bool) -> Vec<LogicalRect> {
    let mut found = Vec::new();

    if let Some(root) = WindowInner::from_pub(ui.window()).window_item_rc() {
        root.visit_descendants(|item| {
            if item.is_visible() && wanted(item) {
                found.push(frame(item));
            }
            ControlFlow::<()>::Continue(())
        });
    }

    found
}

pub(super) fn all_labelled(ui: &AppWindow, label: &str) -> Vec<LogicalRect> {
    matching(ui, |item| label_of(item) == label)
}

pub(super) fn all_starting_with(ui: &AppWindow, start: &str) -> Vec<LogicalRect> {
    matching(ui, |item| label_of(item).starts_with(start))
}

pub(super) fn starting_with(ui: &AppWindow, start: &str) -> LogicalRect {
    first(all_starting_with(ui, start), start)
}

pub(super) fn inside(ui: &AppWindow, area: LogicalRect, label: &str) -> LogicalRect {
    first(
        all_labelled(ui, label)
            .into_iter()
            .filter(|found| area.contains_rect(found))
            .collect(),
        label,
    )
}

pub(super) fn labelled(ui: &AppWindow, label: &str) -> LogicalRect {
    first(all_labelled(ui, label), label)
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

pub(super) fn page_area(ui: &AppWindow) -> LogicalRect {
    let layout = ui.global::<ShellLayout>();
    let window = ui.window().size().to_logical(ui.window().scale_factor());

    LogicalRect::from_untyped(&Rect::new(
        Point2D::new(layout.get_left(), layout.get_top()),
        Size2D::new(
            window.width - layout.get_left() - layout.get_right(),
            window.height - layout.get_top() - layout.get_bottom(),
        ),
    ))
}

pub(super) fn click_in_page(pump: &Pump, ui: &AppWindow, label: &str) {
    click(pump, ui, middle(inside(ui, page_area(ui), label)));
}

pub(super) fn click_labelled(pump: &Pump, ui: &AppWindow, label: &str) {
    click(pump, ui, middle(labelled(ui, label)));
}
