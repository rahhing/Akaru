use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    ops::ControlFlow,
    path::PathBuf,
};

use i_slint_core::{
    accessibility::{
        AccessibleStringProperty, SupportedAccessibilityAction, nearest_accessible_item,
    },
    input::FocusReason,
    item_tree::ParentItemTraversalMode,
    items::{
        AccessibleRole, BasicBorderRectangle, BorderRectangle, Clip, ClippedImage, ComplexText,
        Flickable, FocusScope, ImageItem, ItemRc, Opacity, Rectangle, SimpleText, TextInput,
        TouchArea,
    },
    lengths::{LogicalPoint, LogicalRect},
    window::WindowInner,
};
use slint::{
    ComponentHandle, PhysicalSize,
    platform::{Key, WindowEvent},
};

use super::{Shots, pages, settle, window};
use crate::{
    AppWindow, FocusState, HomeData, Ids, Motion, MusicData, NavState, PageKind, ScheduleData,
    SpotlightData, StreamingData, WatchOrderData,
};

const SIZE: PhysicalSize = PhysicalSize {
    width: 1440,
    height: 900,
};
const SETTLE_STEP: std::time::Duration = std::time::Duration::from_millis(48);
const CURSOR_VALUES: i32 = 48;
const RING_REACH: f32 = 14.0;
const WALKED_STEPS: usize = 24;
const SMALLEST_TARGET: f32 = 4.0;
const SHARED_AREA: f32 = 0.6;
const NEEDS_NAMES: &str = "the excuses name elements, which only the live build or one made with SLINT_EMIT_DEBUG_INFO=1 knows";

thread_local! {
    static AUDIT: RefCell<Option<Vec<Finding>>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fault {
    HiddenByAnotherControl,
    NoRole,
    NoName,
    SharesAnotherControl,
    NoFocusTarget,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Finding {
    fault: Fault,
    state: String,
    control: String,
    place: String,
}

#[derive(Clone, Copy, Debug)]
struct Exception {
    fault: Fault,
    control: &'static str,
    reason: Reason,
}

#[derive(Clone, Copy, Debug)]
enum Reason {
    AKeyDoesTheSame,
    EscapeClosesIt,
    LightsUpBeyondItsClickArea,
    OnlyFollowsThePointer,
    SameActionOnAnotherControl,
    TheDesktopHasKeysForIt,
}

pub(super) struct Clickable {
    pub(super) item: ItemRc,
    pub(super) control: ItemRc,
    pub(super) rect: LogicalRect,
}

struct Cursor {
    get: fn(&AppWindow) -> i32,
    set: fn(&AppWindow, i32),
}

macro_rules! cursor {
    ($global:ident, $get:ident, $set:ident) => {
        Cursor {
            get: |ui| ui.global::<$global>().$get(),
            set: |ui, value| ui.global::<$global>().$set(value),
        }
    };
}

const CURSORS: [Cursor; 13] = [
    cursor!(FocusState, get_row, set_row),
    cursor!(FocusState, get_item, set_item),
    cursor!(FocusState, get_index, set_index),
    cursor!(HomeData, get_action_index, set_action_index),
    cursor!(MusicData, get_player_focus, set_player_focus),
    cursor!(MusicData, get_queue_focus, set_queue_focus),
    cursor!(NavState, get_more_focus, set_more_focus),
    cursor!(ScheduleData, get_overlay_focus, set_overlay_focus),
    cursor!(SpotlightData, get_cover, set_cover),
    cursor!(SpotlightData, get_row, set_row),
    cursor!(SpotlightData, get_tool, set_tool),
    cursor!(StreamingData, get_focused_result, set_focused_result),
    cursor!(WatchOrderData, get_focused, set_focused),
];

type Place = fn(&AppWindow, i32);

const PLACES: [Place; 3] = [everywhere, on_the_player_controls, on_a_spotlight_cover];

fn everywhere(ui: &AppWindow, value: i32) {
    for cursor in &CURSORS {
        (cursor.set)(ui, value);
    }
}

fn on_the_player_controls(ui: &AppWindow, control: i32) {
    let state = ui.global::<FocusState>();

    everywhere(ui, -1);
    state.set_row(ui.global::<Ids>().get_player_controls_row());
    state.set_item(control);
}

fn on_a_spotlight_cover(ui: &AppWindow, cover: i32) {
    everywhere(ui, -1);
    ui.global::<SpotlightData>().set_cover(cover);
}

fn overlap(a: LogicalRect, b: LogicalRect) -> LogicalRect {
    a.intersection(&b).unwrap_or_default()
}

pub(super) fn placed(item: &ItemRc) -> LogicalRect {
    let geometry = item.geometry();

    LogicalRect::new(item.map_to_window(geometry.origin), geometry.size)
}

fn ancestors(item: &ItemRc) -> impl Iterator<Item = ItemRc> {
    std::iter::successors(
        item.parent_item(ParentItemTraversalMode::StopAtPopups),
        |item| item.parent_item(ParentItemTraversalMode::StopAtPopups),
    )
}

pub(super) fn shown(item: &ItemRc) -> LogicalRect {
    ancestors(item)
        .filter(|parent| {
            parent.downcast::<Flickable>().is_some()
                || parent
                    .downcast::<Clip>()
                    .is_some_and(|clip| clip.as_pin_ref().clip())
        })
        .fold(placed(item), |rect, parent| overlap(rect, placed(&parent)))
}

pub(super) fn every_item(ui: &AppWindow) -> Vec<ItemRc> {
    let root = WindowInner::from_pub(ui.window()).window_item_rc().unwrap();
    let mut items = vec![root.clone()];

    root.visit_descendants(|item| {
        items.push(item.clone());

        ControlFlow::<()>::Continue(())
    });

    items
}

fn takes_clicks(item: &ItemRc) -> bool {
    item.downcast::<TouchArea>().is_some_and(|touch| {
        let touch = touch.as_pin_ref();

        touch.enabled() && touch.clicked.has_handler()
    })
}

fn stops_clicks(item: &ItemRc) -> bool {
    item.downcast::<TouchArea>()
        .is_some_and(|touch| touch.as_pin_ref().enabled())
}

fn samples(rect: LogicalRect) -> [LogicalPoint; 5] {
    let (x, y) = (rect.size.width, rect.size.height);

    let at = |across: f32, down: f32| {
        LogicalPoint::new(rect.origin.x + x * across, rect.origin.y + y * down)
    };

    [
        at(0.5, 0.5),
        at(0.1, 0.1),
        at(0.9, 0.1),
        at(0.1, 0.9),
        at(0.9, 0.9),
    ]
}

pub(super) fn clickables(items: &[ItemRc]) -> Vec<Clickable> {
    let screens: Vec<_> = items
        .iter()
        .filter(|item| stops_clicks(item))
        .map(|item| (item, shown(item)))
        .collect();

    screens
        .iter()
        .enumerate()
        .filter(|(_, (item, rect))| {
            takes_clicks(item)
                && rect.size.width > SMALLEST_TARGET
                && rect.size.height > SMALLEST_TARGET
        })
        .filter(|(index, (_, rect))| {
            samples(*rect).into_iter().any(|point| {
                !screens[index + 1..]
                    .iter()
                    .any(|(_, above)| above.contains(point))
            })
        })
        .map(|(_, (item, rect))| Clickable {
            item: (*item).clone(),
            control: nearest_accessible_item((*item).clone()),
            rect: *rect,
        })
        .collect()
}

fn identity(item: &ItemRc) -> String {
    format!("{item:?}")
}

pub(super) fn field_label(item: &ItemRc) -> String {
    label(&nearest_accessible_item(item.clone()))
}

pub(super) fn label(item: &ItemRc) -> String {
    item.accessible_string_property(AccessibleStringProperty::Label)
        .unwrap_or_default()
        .to_string()
}

fn names(item: &ItemRc) -> String {
    std::iter::once(item.clone())
        .chain(ancestors(item))
        .filter_map(|item| {
            item.element_type_names_and_ids(0)?
                .into_iter()
                .map(|(kind, id)| if id.is_empty() { kind } else { id })
                .next_back()
        })
        .take(4)
        .map(|name| name.to_string())
        .collect::<Vec<_>>()
        .join(" < ")
}

fn elements_have_names(ui: &AppWindow) -> bool {
    every_item(ui).iter().any(|item| !names(item).is_empty())
}

fn is_control(role: AccessibleRole) -> bool {
    !matches!(
        role,
        AccessibleRole::None
            | AccessibleRole::Groupbox
            | AccessibleRole::Image
            | AccessibleRole::List
            | AccessibleRole::TabList
            | AccessibleRole::TabPanel
            | AccessibleRole::Table
            | AccessibleRole::Text
            | AccessibleRole::Tree
    )
}

fn hides_what_it_holds(item: &ItemRc) -> bool {
    !matches!(
        item.accessible_role(),
        AccessibleRole::None | AccessibleRole::Spinbox
    ) && item
        .supported_accessibility_actions()
        .contains(SupportedAccessibilityAction::Default)
}

pub(super) fn buried_controls(ui: &AppWindow) -> Vec<(String, String)> {
    every_item(ui)
        .into_iter()
        .filter(|item| {
            is_control(item.accessible_role()) && item.is_visible() && !shown(item).is_empty()
        })
        .filter_map(|item| {
            let outer = ancestors(&item).find(hides_what_it_holds)?;

            Some((label(&item), label(&outer)))
        })
        .filter(|(inner, outer)| !outer.contains(inner.as_str()))
        .collect()
}

fn look(item: &ItemRc) -> Option<String> {
    if let Some(opacity) = item.downcast::<Opacity>() {
        return Some(format!("{}", opacity.as_pin_ref().opacity()));
    }
    if let Some(shape) = item.downcast::<Rectangle>() {
        return Some(format!("{:?}", shape.as_pin_ref().background()));
    }
    if let Some(shape) = item.downcast::<BasicBorderRectangle>() {
        let shape = shape.as_pin_ref();

        return Some(format!(
            "{:?} {:?} {:?}",
            shape.background(),
            shape.border_color(),
            shape.border_width()
        ));
    }

    if let Some(word) = item.downcast::<ComplexText>() {
        return Some(format!("{:?}", word.as_pin_ref().color()));
    }
    if let Some(word) = item.downcast::<SimpleText>() {
        return Some(format!("{:?}", word.as_pin_ref().color()));
    }
    if let Some(sign) = item.downcast::<ImageItem>() {
        return Some(format!("{:?}", sign.as_pin_ref().colorize()));
    }
    if let Some(sign) = item.downcast::<ClippedImage>() {
        return Some(format!("{:?}", sign.as_pin_ref().colorize()));
    }

    let shape = item.downcast::<BorderRectangle>()?;
    let shape = shape.as_pin_ref();

    Some(format!(
        "{:?} {:?} {:?}",
        shape.background(),
        shape.border_color(),
        shape.border_width()
    ))
}

fn looks(ui: &AppWindow) -> Looks {
    every_item(ui)
        .into_iter()
        .filter_map(|item| {
            let seen = format!("{} {:?}", look(&item)?, item.geometry().size);

            Some((identity(&item), (item, seen)))
        })
        .collect()
}

fn marks(rect: LogicalRect, mark: LogicalRect) -> bool {
    let around = rect.inflate(RING_REACH, RING_REACH);

    around.contains_rect(&mark) && mark.size.width > 1.0 && mark.size.height > 1.0
}

fn typed_into(items: &[ItemRc]) -> BTreeSet<String> {
    items
        .iter()
        .filter(|item| {
            item.downcast::<TextInput>()
                .is_some_and(|input| input.as_pin_ref().enabled())
                || item.downcast::<FocusScope>().is_some_and(|scope| {
                    let scope = scope.as_pin_ref();

                    scope.enabled() && scope.focus_on_tab_navigation()
                })
        })
        .map(|item| identity(&nearest_accessible_item(item.clone())))
        .collect()
}

type Looks = HashMap<String, (ItemRc, String)>;

fn lit(resting: &Looks, now: Looks, wanted: &[&Clickable]) -> BTreeSet<String> {
    let lit: Vec<_> = now
        .into_iter()
        .filter(|(key, (_, look))| resting.get(key).is_none_or(|(_, resting)| resting != look))
        .map(|(_, (item, _))| placed(&item))
        .collect();

    wanted
        .iter()
        .filter(|clickable| {
            let rect = placed(&clickable.item);

            lit.iter().any(|mark| marks(rect, *mark))
        })
        .map(|clickable| identity(&clickable.item))
        .collect()
}

fn walked(ui: &AppWindow, wanted: &[&Clickable]) -> BTreeSet<String> {
    let window = WindowInner::from_pub(ui.window());
    let before = window.focus_item.borrow().upgrade();
    let resting = looks(ui);
    let mut found = BTreeSet::new();

    for key in [Key::DownArrow, Key::Tab] {
        for _ in 0..WALKED_STEPS {
            let text: slint::SharedString = key.into();

            ui.window()
                .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            ui.window()
                .dispatch_event(WindowEvent::KeyReleased { text });
            slint::platform::update_timers_and_animations();

            found.extend(lit(&resting, looks(ui), wanted));
        }
    }

    match before {
        Some(item) => window.set_focus_item(&item, true, FocusReason::Programmatic),
        None => ui.invoke_reclaim_keys(),
    }
    found
}

fn marked(ui: &AppWindow, wanted: &[&Clickable]) -> BTreeSet<String> {
    let state = ui.global::<FocusState>();
    let kept: Vec<_> = CURSORS.iter().map(|cursor| (cursor.get)(ui)).collect();
    let visible = state.get_visible();
    let mut found = BTreeSet::new();

    everywhere(ui, -1);
    state.set_visible(false);
    slint::platform::update_timers_and_animations();

    let resting = looks(ui);

    state.set_everywhere(true);
    state.set_visible(true);

    let home_menu = ui.global::<HomeData>().get_actions_row();
    let values = (0..CURSOR_VALUES).chain([home_menu]);
    let steps = PLACES
        .iter()
        .flat_map(|place| values.clone().map(move |value| (place, value)));

    for (place, value) in steps {
        if found.len() == wanted.len() {
            break;
        }

        place(ui, value);
        found.extend(lit(&resting, looks(ui), wanted));

        slint::platform::update_timers_and_animations();
        found.extend(lit(&resting, looks(ui), wanted));
    }

    state.set_everywhere(false);
    state.set_visible(visible);

    for (cursor, value) in CURSORS.iter().zip(kept) {
        (cursor.set)(ui, value);
    }

    if found.len() < wanted.len() {
        found.extend(walked(ui, wanted));
    }
    found
}

fn describe(clickable: &Clickable) -> (String, String) {
    let role = clickable.control.accessible_role();
    let label = label(&clickable.control);
    let name = names(&clickable.item);
    let rect = clickable.rect;

    let control = if is_control(role) && !label.is_empty() {
        format!("{role:?} {label:?}")
    } else {
        format!("{role:?} {label:?} {name}")
    };
    let place = format!(
        "{:.0}x{:.0} at {:.0},{:.0} {name}",
        rect.size.width, rect.size.height, rect.origin.x, rect.origin.y
    );

    (control, place)
}

pub(super) fn focused_control(ui: &AppWindow) -> Option<String> {
    let item = natively_focused(ui)?;
    let control = nearest_accessible_item(item);

    is_control(control.accessible_role()).then(|| {
        let rect = placed(&control);

        format!(
            "{:?} {} at {:.0},{:.0}",
            control.accessible_role(),
            label(&control),
            rect.origin.x,
            rect.origin.y
        )
    })
}

pub(super) fn focus_is_in_a_sheet(ui: &AppWindow) -> bool {
    std::iter::successors(natively_focused(ui), |item| {
        item.parent_item(ParentItemTraversalMode::StopAtPopups)
    })
    .any(|item| {
        item.downcast::<FocusScope>()
            .is_some_and(|scope| !scope.as_pin_ref().focus_on_tab_navigation())
    })
}

fn natively_focused(ui: &AppWindow) -> Option<ItemRc> {
    WindowInner::from_pub(ui.window())
        .focus_item
        .borrow()
        .upgrade()
}

fn faults(ui: &AppWindow) -> Vec<(Fault, String, String)> {
    let state = ui.global::<FocusState>();
    let motion = ui.global::<Motion>();
    let moving = motion.get_live();

    motion.set_live(false);
    state.set_tabbing(ui.get_page() != PageKind::Player);

    let found = faults_when_tabbing(ui);

    state.set_tabbing(false);
    motion.set_live(moving);
    found
}

fn faults_when_tabbing(ui: &AppWindow) -> Vec<(Fault, String, String)> {
    let items = every_item(ui);
    let clickables = clickables(&items);
    let native = typed_into(&items);

    let mut areas: BTreeMap<String, f32> = BTreeMap::new();

    for clickable in &clickables {
        let area = placed(&clickable.item).area();
        let largest = areas.entry(identity(&clickable.control)).or_default();

        *largest = largest.max(area);
    }

    let mut unfocused = Vec::new();
    let mut found: Vec<_> = buried_controls(ui)
        .into_iter()
        .map(|(inner, outer)| (Fault::HiddenByAnotherControl, inner, outer))
        .collect();

    for clickable in &clickables {
        let key = identity(&clickable.control);
        let shares = placed(&clickable.item).area() < areas[&key] * SHARED_AREA;

        let fault = if !is_control(clickable.control.accessible_role()) {
            Some(Fault::NoRole)
        } else if label(&clickable.control).trim().is_empty() {
            Some(Fault::NoName)
        } else if shares {
            Some(Fault::SharesAnotherControl)
        } else {
            None
        };

        if let Some(fault) = fault {
            let (control, place) = describe(clickable);

            found.push((fault, control, place));
        }
        if !native.contains(&key) {
            unfocused.push(clickable);
        }
    }

    let marked = marked(ui, &unfocused);

    found.extend(
        unfocused
            .into_iter()
            .filter(|clickable| !marked.contains(&identity(&clickable.item)))
            .map(|clickable| {
                let (control, place) = describe(clickable);

                (Fault::NoFocusTarget, control, place)
            }),
    );
    found
}

pub(super) fn audits(shots: &Shots, state: &str) -> bool {
    let auditing = AUDIT.with_borrow(Option::is_some);

    if auditing {
        settle(&shots.pump, SETTLE_STEP);

        let found = faults(&shots.ui);

        AUDIT.with_borrow_mut(|findings| {
            findings
                .get_or_insert_default()
                .extend(found.into_iter().map(|(fault, control, place)| Finding {
                    fault,
                    state: state.to_owned(),
                    control,
                    place,
                }));
        });
    }

    auditing
}

fn excuse(finding: &Finding, allowed: &[Exception]) -> Option<Reason> {
    allowed
        .iter()
        .find(|exception| {
            exception.fault == finding.fault
                && (finding.control.contains(exception.control)
                    || finding.place.contains(exception.control))
        })
        .map(|exception| exception.reason)
}

fn everything_is_reachable(allowed: &[Exception], fixture: impl FnOnce(&Shots)) {
    let (pump, ui, _context) = window(SIZE);

    let shots = Shots {
        pump,
        ui,
        output: PathBuf::new(),
        size: SIZE,
    };

    if !elements_have_names(&shots.ui) {
        println!("skipped: {NEEDS_NAMES}");
        return;
    }

    AUDIT.set(Some(Vec::new()));
    fixture(&shots);

    let findings = AUDIT.take().unwrap_or_default();
    let mut seen = BTreeSet::new();

    let missing: Vec<_> = findings
        .into_iter()
        .filter(|finding| {
            let excuse = excuse(finding, allowed);

            if let Some(reason) = excuse {
                println!("excused, {reason:?} | {}", finding.control);
            }
            excuse.is_none()
        })
        .filter(|finding| seen.insert((finding.fault, finding.control.clone())))
        .collect();

    for finding in &missing {
        println!(
            "{:?} | {} | {} | {}",
            finding.fault, finding.state, finding.control, finding.place
        );
    }

    assert!(
        missing.is_empty(),
        "{} controls cannot be used without a mouse or have no name; excused: {allowed:?}",
        missing.len()
    );
}

macro_rules! reachable_pages {
    ($($page:ident => $test:ident, $fixture:path;)*) => {
        const fn has_an_access_test(page: PageKind) -> bool {
            match page {
                $(PageKind::$page => true,)*
            }
        }

        $(
            #[test]
            fn $test() {
                assert!(has_an_access_test(PageKind::$page));
                everything_is_reachable(&EXCEPTIONS, |shots| {
                    $fixture(shots);
                });
            }
        )*
    };
}

const EXCEPTIONS: [Exception; 37] = [
    Exception {
        fault: Fault::NoFocusTarget,
        control: "Dash::touch",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "Button \"Open Feature",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < Drawer::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < BookReaderPage::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "ShelfArrow::touch",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < OfflineSwitch::root",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "WindowButton::touch",
        reason: Reason::TheDesktopHasKeysForIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < Modal::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < TitlePanel::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < SourceBrowser::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < Rectangle < HomePage::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "RailTouch::root <  < Rectangle < RailViewport::root",
        reason: Reason::OnlyFollowsThePointer,
    },
    Exception {
        fault: Fault::NoRole,
        control: "ScrollBar::touch",
        reason: Reason::OnlyFollowsThePointer,
    },
    Exception {
        fault: Fault::NoRole,
        control: "RailTouch::root < Rectangle <  < SpotlightMotion::root",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoRole,
        control: "PlayerPage::surface",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < TitleMenuPopup::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < ProfileMenu::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < SpotlightOverlay::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < AppWindow::keys",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "StripSides::root",
        reason: Reason::AKeyDoesTheSame,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < MangaReaderPage::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < MangaEntryPage::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < Rectangle < LiveTvDialog::root",
        reason: Reason::EscapeClosesIt,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea <  < SpotlightOverlay::bar",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoRole,
        control: "TouchArea < SearchPage::holder",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoRole,
        control: "BestMatch::open",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoRole,
        control: "FeatureSurface::root",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoRole,
        control: "HoverPopup::touch",
        reason: Reason::OnlyFollowsThePointer,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "HeadingLink::touch < HeadingLink::root < ShelfHeading::root < ResultShelf::root",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "WordTile::touch < WordTile::root < LinkCard::qualities",
        reason: Reason::SameActionOnAnotherControl,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "PillChip::touch < Rectangle < PillChip::root < SpotlightOverlay::all",
        reason: Reason::AKeyDoesTheSame,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "ProgressSegments::cell",
        reason: Reason::AKeyDoesTheSame,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "ChannelList::row-touch",
        reason: Reason::LightsUpBeyondItsClickArea,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "TvGuide::channel-touch",
        reason: Reason::LightsUpBeyondItsClickArea,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "TvGuide::cell-touch",
        reason: Reason::LightsUpBeyondItsClickArea,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "MiniPlayer::drag",
        reason: Reason::AKeyDoesTheSame,
    },
    Exception {
        fault: Fault::NoFocusTarget,
        control: "PillChip::cross",
        reason: Reason::AKeyDoesTheSame,
    },
];

reachable_pages! {
    Home => home_is_reachable, pages::home;
    Libraries => libraries_is_reachable, pages::libraries;
    Library => library_is_reachable, pages::library;
    Discover => discover_is_reachable, pages::discover;
    Title => title_is_reachable, pages::title;
    Player => player_is_reachable, super::super::review_player;
    SignIn => sign_in_is_reachable, pages::sign_in;
    MatchInbox => match_inbox_is_reachable, pages::match_inbox;
    Accounts => accounts_is_reachable, pages::accounts;
    MyLists => my_lists_is_reachable, pages::my_lists;
    Stats => stats_is_reachable, pages::stats;
    Profiles => profiles_is_reachable, pages::profiles;
    Onboarding => onboarding_is_reachable, pages::onboarding;
    Schedule => schedule_is_reachable, super::super::review_schedule;
    Downloads => downloads_is_reachable, super::super::review_downloads;
    Extensions => extensions_is_reachable, super::super::review_extensions;
    Music => music_is_reachable, super::super::review_music;
    Settings => settings_is_reachable, super::super::review_settings;
    SettingsServerSignIn => settings_server_sign_in_is_reachable, pages::settings_server_sign_in;
    Search => search_is_reachable, super::super::review_search;
    LiveTv => live_tv_is_reachable, super::super::review_live_tv;
    AutoDownloader => auto_downloader_is_reachable, super::super::review_auto_downloader;
    Manga => manga_is_reachable, super::super::review_manga;
    MangaTitle => manga_title_is_reachable, pages::manga_title;
    MangaReader => manga_reader_is_reachable, pages::manga_reader;
    Novels => novels_is_reachable, pages::novels;
    Books => books_is_reachable, pages::books;
    BookReader => book_reader_is_reachable, super::super::review_books;
}

#[test]
fn menus_and_sheets_are_reachable() {
    everything_is_reachable(&EXCEPTIONS, pages::pop_outs);
}

#[test]
fn link_is_reachable() {
    everything_is_reachable(&EXCEPTIONS, super::super::review_link);
}

#[test]
fn metadata_sheets_are_reachable() {
    everything_is_reachable(&EXCEPTIONS, super::super::review_metadata);
}

#[test]
fn requests_are_reachable() {
    everything_is_reachable(&EXCEPTIONS, super::super::review_seerr);
}
