use std::{
    cell::{Cell, RefCell},
    ops::ControlFlow,
    rc::Rc,
    time::Duration,
};

use akaru_focus::{Direction, Intent, Rect, spatial};
use i_slint_core::{
    accessibility::nearest_accessible_item,
    input::FocusReason,
    item_tree::{ItemWeak, ParentItemTraversalMode},
    items::{AccessibleRole, Flickable, FocusScope, ItemRc, TextInput, TouchArea},
    lengths::LogicalLength,
    window::WindowInner,
};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{AppWindow, FieldFocus, FocusState, Form, Motion, ShellLayout, keys::Pressed};

const GLIDE_STEP: Duration = Duration::from_millis(16);
const GLIDE_STEPS: u32 = 16;
const FIRST_STEP_TO_COMPARE: u32 = 2;
const STILL: f32 = 0.1;
const BREATHING_ROOM: f32 = 24.0;
const COVERS_THE_WINDOW: f32 = 0.7;
const LONG_WAY: f32 = 0.9;
const PAGE_STEP: f32 = 0.6;

#[derive(Clone)]
struct Stop {
    item: ItemRc,
    rect: Rect,
}

struct Glide {
    flickable: ItemRc,
    from: f32,
    distance: f32,
    steps: u32,
    towards: Option<ItemWeak>,
}

#[derive(Default)]
pub struct Roam {
    last: RefCell<Option<(ItemWeak, Rect)>>,
    behind: RefCell<Vec<ItemWeak>>,
    glide: Rc<Timer>,
    walking: Cell<bool>,
}

fn parents(item: &ItemRc) -> impl Iterator<Item = ItemRc> {
    std::iter::successors(
        item.parent_item(ParentItemTraversalMode::StopAtPopups),
        |item| item.parent_item(ParentItemTraversalMode::StopAtPopups),
    )
}

fn window_rect(item: &ItemRc) -> Rect {
    let geometry = item.geometry();
    let origin = item.map_to_window(geometry.origin);

    Rect::new(
        origin.x,
        origin.y,
        geometry.size.width,
        geometry.size.height,
    )
}

fn is_operable(role: AccessibleRole) -> bool {
    matches!(
        role,
        AccessibleRole::Button
            | AccessibleRole::Checkbox
            | AccessibleRole::Combobox
            | AccessibleRole::ListItem
            | AccessibleRole::RadioButton
            | AccessibleRole::Slider
            | AccessibleRole::Spinbox
            | AccessibleRole::Switch
            | AccessibleRole::Tab
            | AccessibleRole::TextInput
    )
}

fn takes_focus(item: &ItemRc) -> bool {
    item.downcast::<TextInput>()
        .is_some_and(|input| input.as_pin_ref().enabled())
        || item.downcast::<FocusScope>().is_some_and(|scope| {
            let scope = scope.as_pin_ref();

            scope.enabled() && scope.focus_on_tab_navigation()
        })
}

fn is_sheet(item: &ItemRc) -> bool {
    item.downcast::<FocusScope>().is_some_and(|scope| {
        let scope = scope.as_pin_ref();

        scope.enabled() && !scope.focus_on_tab_navigation()
    })
}

fn is_in_a_sheet(ui: &AppWindow) -> bool {
    native(ui).is_some_and(|item| parents(&item).any(|parent| is_sheet(&parent)))
}

fn is_in_a_closed_sheet(item: &ItemRc) -> bool {
    std::iter::once(item.clone())
        .chain(parents(item))
        .filter_map(|item| item.downcast::<FocusScope>())
        .any(|scope| {
            let scope = scope.as_pin_ref();

            !scope.enabled() && !scope.focus_on_tab_navigation()
        })
}

fn can_be_scrolled_to(item: &ItemRc) -> bool {
    item.is_visible()
        || parents(item)
            .find(|parent| parent.downcast::<Flickable>().is_some())
            .is_some_and(|parent| parent.is_visible())
}

fn is_switched_off(item: &ItemRc) -> bool {
    item.downcast::<FocusScope>()
        .is_some_and(|scope| !scope.as_pin_ref().enabled())
}

pub(crate) fn stops_presses(item: &ItemRc) -> bool {
    item.downcast::<TouchArea>().is_some_and(|touch| {
        let touch = touch.as_pin_ref();

        let only_listens = touch.pointer_event.has_handler()
            && !touch.clicked.has_handler()
            && !touch.moved.has_handler()
            && !touch.scroll_event.has_handler();

        touch.enabled() && !only_listens
    })
}

fn covers_the_window(item: &ItemRc, window: Rect) -> bool {
    let rect = window_rect(item);

    rect.width * rect.height >= window.width * window.height * COVERS_THE_WINDOW
        && stops_presses(item)
}

fn root(ui: &AppWindow) -> Option<ItemRc> {
    WindowInner::from_pub(ui.window()).window_item_rc()
}

fn native(ui: &AppWindow) -> Option<ItemRc> {
    WindowInner::from_pub(ui.window())
        .focus_item
        .borrow()
        .upgrade()
}

fn stop(item: &ItemRc) -> Option<Stop> {
    let control = nearest_accessible_item(item.clone());
    let rect = window_rect(&control);

    (takes_focus(item)
        && is_operable(control.accessible_role())
        && rect.width > 1.0
        && rect.height > 1.0
        && can_be_scrolled_to(&control))
    .then(|| Stop {
        item: item.clone(),
        rect,
    })
}

fn stops(scope: &ItemRc, window: Rect) -> Vec<Stop> {
    let mut found = Vec::new();

    scope.visit_descendants(|item| {
        if covers_the_window(item, window) {
            found.clear();
        }
        found.extend(stop(item));

        ControlFlow::<()>::Continue(())
    });
    found
}

fn longer_than_its_view(item: &ItemRc) -> bool {
    item.downcast::<Flickable>().is_some_and(|flickable| {
        let flickable = flickable.as_pin_ref();

        flickable.content_height().get() > item.geometry().size.height + 1.0
    })
}

fn outer_page(item: &ItemRc) -> Option<ItemRc> {
    parents(item).filter(longer_than_its_view).last()
}

fn scroll_to(flickable: &ItemRc, offset: f32) {
    if let Some(flickable) = flickable.downcast::<Flickable>() {
        flickable
            .as_pin_ref()
            .content_y
            .set(LogicalLength::new(offset));
    }
}

fn position_of(flickable: &ItemRc) -> f32 {
    flickable
        .downcast::<Flickable>()
        .map(|flickable| flickable.as_pin_ref().content_y().get())
        .unwrap_or_default()
}

fn reachable(page: &ItemRc, from: f32, distance: f32) -> Option<f32> {
    let content = page
        .downcast::<Flickable>()?
        .as_pin_ref()
        .content_height()
        .get();
    let lowest = (page.geometry().size.height - content).min(0.0);
    let distance = (from + distance).clamp(lowest, 0.0) - from;

    (distance.abs() >= 1.0).then_some(distance)
}

fn way_into_view(ui: &AppWindow, item: &ItemRc) -> Option<(ItemRc, f32)> {
    let page = outer_page(item)?;
    let layout = ui.global::<ShellLayout>();

    let view = window_rect(&page);
    let rect = window_rect(&nearest_accessible_item(item.clone()));
    let top = view.y + layout.get_page_top() + BREATHING_ROOM;
    let bottom = view.y + view.height - layout.get_bottom_overlay() - BREATHING_ROOM;

    let distance = if rect.y < top {
        top - rect.y
    } else if rect.y + rect.height > bottom {
        (bottom - rect.y - rect.height).max(top - rect.y)
    } else {
        0.0
    };

    Some((page, distance))
}

impl Roam {
    pub fn bind(self: &Rc<Self>, ui: &AppWindow) {
        let state = ui.global::<FocusState>();
        let weak = ui.as_weak();
        let roam = self.clone();

        state.on_sheet_opened(move || {
            if let Some(ui) = weak.upgrade() {
                roam.remember_behind(&ui);
            }
        });

        let weak = ui.as_weak();
        let roam = self.clone();

        state.on_sheet_closed(move || {
            if let Some(ui) = weak.upgrade() {
                roam.return_behind(&ui);
            }
        });

        let weak = ui.as_weak();
        let roam = self.clone();

        state.on_settle(move || {
            if let Some(ui) = weak.upgrade() {
                roam.settle(&ui);
            }
        });

        let weak = ui.as_weak();
        let roam = self.clone();

        state.on_recover(move || {
            if let Some(ui) = weak.upgrade() {
                roam.recover(&ui);
            }
        });

        let weak = ui.as_weak();

        state.on_rests_on_a_control(move || {
            weak.upgrade()
                .and_then(|ui| native(&ui))
                .is_some_and(|item| item.downcast::<TextInput>().is_none() && stop(&item).is_some())
        });

        let weak = ui.as_weak();
        let roam = self.clone();

        state.on_step(move |right, down| {
            if let Some(ui) = weak.upgrade() {
                let direction = match (right, down) {
                    (1, _) => Direction::Right,
                    (-1, _) => Direction::Left,
                    (_, 1) => Direction::Down,
                    _ => Direction::Up,
                };

                if !roam.step(&ui, direction) && !roam.is_on_a_control(&ui) {
                    roam.enter(&ui, direction);
                }
            }
        });
    }

    pub fn settle(self: &Rc<Self>, ui: &AppWindow) {
        let weak = ui.as_weak();
        let roam = self.clone();

        Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                roam.recover(&ui);
            }
        });
    }

    fn remember_behind(&self, ui: &AppWindow) {
        let touched = ui.global::<Form>().get_touch();

        let behind = native(ui)
            .filter(|item| !(touched && item.downcast::<TextInput>().is_some()))
            .map(|item| item.downgrade())
            .unwrap_or_default();

        self.behind.borrow_mut().push(behind);
        self.count_sheets(ui);
    }

    fn return_behind(&self, ui: &AppWindow) {
        let behind = self.behind.borrow_mut().pop();

        self.count_sheets(ui);

        match behind
            .and_then(|item| item.upgrade())
            .filter(can_be_scrolled_to)
        {
            Some(item) => self.go_back_to(ui, &item),
            None => self.recover(ui),
        }
    }

    fn go_back_to(&self, ui: &AppWindow, item: &ItemRc) {
        if item.downcast::<TextInput>().is_none() {
            ui.global::<FieldFocus>().set_editing(false);
        }

        self.focus(ui, item);
    }

    pub fn is_on_a_control(&self, ui: &AppWindow) -> bool {
        native(ui).is_some_and(|item| stop(&item).is_some())
    }

    pub fn keeps_from_the_page(&self, ui: &AppWindow, pressed: &Pressed) -> bool {
        let closes = matches!(
            pressed.routed().intent,
            Some(Intent::Back | Intent::Dismiss)
        );
        let for_the_list =
            ui.global::<FocusState>().get_cursor() && (closes || !self.is_on_a_control(ui));

        is_in_a_sheet(ui) && !for_the_list
    }

    pub fn is_walking(&self, ui: &AppWindow) -> bool {
        self.walking.get() && self.is_on_a_control(ui)
    }

    pub fn walk(&self, ui: &AppWindow, backwards: bool) {
        let state = ui.global::<FocusState>();

        state.set_tabbing(true);

        if self.tab(ui, backwards) {
            self.walking.set(true);
            state.set_visible(false);
        } else {
            self.release(ui);
        }
    }

    pub fn release(&self, ui: &AppWindow) {
        self.walking.set(false);
        ui.invoke_reclaim_keys();
        ui.global::<FocusState>().set_visible(true);
    }

    pub fn leave(&self, ui: &AppWindow) {
        self.last.take();
        self.walking.set(false);
        ui.global::<FocusState>().set_tabbing(false);
        self.glide.stop();
        self.forget_closed_sheets(ui);
    }

    fn forget_closed_sheets(&self, ui: &AppWindow) -> Option<ItemRc> {
        let still_open = root(ui).is_some_and(|root| {
            root.visit_descendants(|item| match is_sheet(item) && item.is_visible() {
                true => ControlFlow::Break(()),
                false => ControlFlow::Continue(()),
            })
            .is_some()
        });

        if still_open {
            return None;
        }

        let behind = self.behind.take();

        ui.global::<FocusState>().set_cursor(false);
        self.count_sheets(ui);

        behind.first()?.upgrade()
    }

    fn count_sheets(&self, ui: &AppWindow) {
        let open = self.behind.borrow().len();

        ui.global::<FocusState>()
            .set_sheets(i32::try_from(open).unwrap_or(i32::MAX));
    }

    pub fn recover(&self, ui: &AppWindow) {
        let had_a_sheet = !self.behind.borrow().is_empty();
        let behind = had_a_sheet.then(|| self.forget_closed_sheets(ui)).flatten();
        let holds_on = |item: &ItemRc| {
            can_be_scrolled_to(item)
                && !is_switched_off(item)
                && !(had_a_sheet && is_in_a_closed_sheet(item))
        };

        if let Some(item) = native(ui).filter(holds_on) {
            if let Some(stop) = stop(&item) {
                self.remember(&stop);
            }
            return;
        }

        if let Some(item) = behind.filter(can_be_scrolled_to) {
            self.go_back_to(ui, &item);
            return;
        }

        let on_a_sheet = !self.behind.borrow().is_empty();
        let neighbour = self
            .last
            .borrow()
            .as_ref()
            .filter(|_| on_a_sheet || self.walking.get() || ui.global::<FocusState>().get_roaming())
            .map(|(_, rect)| *rect)
            .and_then(|rect| self.closest(ui, rect));

        match neighbour {
            Some(stop) => self.land(ui, stop),
            None => ui.invoke_reclaim_keys(),
        }
    }

    fn closest(&self, ui: &AppWindow, rect: Rect) -> Option<Stop> {
        let root = root(ui)?;
        let distance = |stop: &Stop| (stop.rect.x - rect.x).hypot(stop.rect.y - rect.y);

        stops(&root, window_rect(&root))
            .into_iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    pub fn step(&self, ui: &AppWindow, direction: Direction) -> bool {
        let Some(from) = native(ui) else {
            return false;
        };
        let Some(root) = root(ui) else { return false };
        let Some(here) = stop(&from) else {
            return false;
        };

        let scope = parents(&from).find(is_sheet).unwrap_or(root.clone());
        let around = stops(&scope, window_rect(&root));
        let rects: Vec<_> = around.iter().map(|stop| stop.rect).collect();

        let next = spatial::nearest(here.rect, &rects, direction)
            .map(|index| around[index].clone())
            .filter(|stop| stop.item != from);

        let room = window_rect(&outer_page(&from).unwrap_or(root)).height * LONG_WAY;
        let far = next
            .as_ref()
            .is_none_or(|stop| (stop.rect.y - here.rect.y).abs() > room && !stop.item.is_visible());

        if far && self.scroll(ui, direction) {
            return true;
        }

        next.map(|stop| self.land(ui, stop)).is_some()
    }

    pub fn scroll(&self, ui: &AppWindow, direction: Direction) -> bool {
        let page = match native(ui).and_then(|item| outer_page(&item)) {
            Some(page) => Some(page),
            None if is_in_a_sheet(ui) => None,
            None => root(ui).and_then(|root| {
                root.visit_descendants(|item| match longer_than_its_view(item) {
                    true => ControlFlow::Break(item.clone()),
                    false => ControlFlow::Continue(()),
                })
            }),
        };
        let Some(page) = page else { return false };

        let view = page.geometry().size.height * PAGE_STEP;
        let distance = match direction {
            Direction::Up => view,
            Direction::Down => -view,
            Direction::Left | Direction::Right => return false,
        };

        self.scroll_by(ui, page, distance, None)
    }

    pub fn enter(&self, ui: &AppWindow, direction: Direction) -> bool {
        let Some(root) = root(ui) else { return false };
        let returning = self
            .last
            .borrow()
            .as_ref()
            .and_then(|(item, _)| item.upgrade())
            .filter(ItemRc::is_visible)
            .and_then(|item| stop(&item));

        let scope = native(ui)
            .and_then(|item| {
                std::iter::once(item.clone())
                    .chain(parents(&item))
                    .find(is_sheet)
            })
            .unwrap_or(root.clone());
        let visible: Vec<_> = stops(&scope, window_rect(&root))
            .into_iter()
            .filter(|stop| stop.item.is_visible())
            .collect();
        let rects: Vec<_> = visible.iter().map(|stop| stop.rect).collect();

        returning
            .filter(|stop| visible.iter().any(|seen| seen.item == stop.item))
            .or_else(|| spatial::first(&rects, direction).map(|index| visible[index].clone()))
            .map(|stop| self.land(ui, stop))
            .is_some()
    }

    pub fn tab(&self, ui: &AppWindow, backwards: bool) -> bool {
        let Some(root) = root(ui) else { return false };
        let around = stops(&root, window_rect(&root));
        let here = native(ui).and_then(|item| around.iter().position(|stop| stop.item == item));

        let next = match (here, backwards) {
            (Some(index), true) => index.checked_sub(1),
            (Some(index), false) => Some(index + 1),
            (None, true) => around.len().checked_sub(1),
            (None, false) => Some(0),
        };

        next.and_then(|index| around.get(index))
            .map(|stop| self.land(ui, stop.clone()))
            .is_some()
    }

    fn focus(&self, ui: &AppWindow, item: &ItemRc) {
        WindowInner::from_pub(ui.window()).set_focus_item(item, true, FocusReason::TabNavigation);
    }

    fn land(&self, ui: &AppWindow, stop: Stop) {
        if stop.item.downcast::<TextInput>().is_none() {
            ui.global::<FieldFocus>().set_editing(false);
        }

        self.focus(ui, &stop.item);
        self.bring_into_view(ui, &stop);
        self.remember(&stop);
    }

    fn remember(&self, stop: &Stop) {
        self.last.replace(Some((stop.item.downgrade(), stop.rect)));
    }

    fn bring_into_view(&self, ui: &AppWindow, stop: &Stop) {
        self.glide.stop();

        if let Some((page, distance)) = way_into_view(ui, &stop.item) {
            self.scroll_by(ui, page, distance, Some(stop.item.downgrade()));
        }
    }

    fn scroll_by(
        &self,
        ui: &AppWindow,
        page: ItemRc,
        distance: f32,
        towards: Option<ItemWeak>,
    ) -> bool {
        let Some(flickable) = page.downcast::<Flickable>() else {
            return false;
        };

        let from = flickable.as_pin_ref().content_y().get();

        let Some(distance) = reachable(&page, from, distance) else {
            return false;
        };

        if ui.global::<Motion>().get_on() {
            self.glide(
                ui,
                Glide {
                    flickable: page,
                    from,
                    distance,
                    steps: GLIDE_STEPS,
                    towards,
                },
            );
        } else {
            scroll_to(&page, from + distance);
            self.glide(
                ui,
                Glide {
                    flickable: page,
                    from: from + distance,
                    distance: 0.0,
                    steps: 1,
                    towards,
                },
            );
        }
        true
    }

    fn glide(&self, ui: &AppWindow, glide: Glide) {
        let taken = Cell::new(0);
        let from = Cell::new(glide.from);
        let distance = Cell::new(glide.distance);
        let expected = Cell::new(glide.from);
        let carried_to = Cell::new(None);
        let timer = Rc::downgrade(&self.glide);
        let weak = ui.as_weak();

        self.glide.start(TimerMode::Repeated, GLIDE_STEP, move || {
            let step = taken.get() + 1;
            let left = 1.0 - step as f32 / glide.steps as f32;
            let now = position_of(&glide.flickable);

            let moved_by_another = step > 1 && (now - expected.get()).abs() > 1.0;
            let carried_by_the_toolkit = moved_by_another && step == FIRST_STEP_TO_COMPARE;

            if carried_by_the_toolkit {
                let before = carried_to.replace(Some(now));

                if before.is_none_or(|before: f32| (now - before).abs() > STILL) {
                    return;
                }
                carried_to.set(None);
            }

            let moved_by_hand = moved_by_another && !carried_by_the_toolkit;
            let offset = if carried_by_the_toolkit {
                now
            } else {
                from.get() + distance.get() * (1.0 - left.powi(3))
            };

            if !moved_by_another {
                scroll_to(&glide.flickable, offset);
                taken.set(step);
                expected.set(offset);

                if step < glide.steps {
                    return;
                }
            }

            let rest = glide
                .towards
                .as_ref()
                .filter(|_| !moved_by_hand)
                .and_then(ItemWeak::upgrade)
                .zip(weak.upgrade())
                .and_then(|(item, ui)| way_into_view(&ui, &item))
                .and_then(|(_, rest)| reachable(&glide.flickable, offset, rest));

            if let Some(rest) = rest {
                from.set(offset);
                distance.set(rest);
                taken.set(0);
            } else if let Some(timer) = timer.upgrade() {
                timer.stop();
            }
        });
    }
}
