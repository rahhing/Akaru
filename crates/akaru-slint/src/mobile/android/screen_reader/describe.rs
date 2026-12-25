use accesskit::{Action, ActionData, ActionRequest, Live, Node, NodeId, Rect, Role, Toggled};
use i_slint_core::{
    accessibility::{
        AccessibilityAction, AccessibleStringProperty, SupportedAccessibilityAction,
        accessible_descendents, find_text_input, nearest_accessible_item,
    },
    items::{AccessibleRole, InputType, ItemRc, WindowItem},
    lengths::LogicalPoint,
    window::{PopupWindow, PopupWindowLocation},
};

use super::places::Places;

const YES: &str = "true";

struct Popup {
    owner: NodeId,
    root: ItemRc,
    place: LogicalPoint,
}

pub struct Description<'a> {
    scale: f64,
    places: &'a mut Places,
    popups: Vec<Popup>,
    nodes: Vec<(NodeId, Node)>,
    written_in: Option<NodeId>,
}

impl<'a> Description<'a> {
    pub fn new(scale: f32, places: &'a mut Places) -> Self {
        Self {
            scale: f64::from(scale),
            places,
            popups: Vec::new(),
            nodes: Vec::new(),
            written_in: None,
        }
    }

    pub fn window(&mut self, root: &ItemRc, popups: &[PopupWindow]) -> NodeId {
        self.popups = popups
            .iter()
            .filter_map(|popup| self.popup(root, popup))
            .collect();

        self.item(root, LogicalPoint::default())
    }

    pub fn written_in(&self) -> Option<NodeId> {
        self.written_in
    }

    pub fn finish(self) -> Vec<(NodeId, Node)> {
        self.nodes
    }

    fn popup(&mut self, root: &ItemRc, popup: &PopupWindow) -> Option<Popup> {
        let PopupWindowLocation::ChildWindow(place) = popup.location else {
            return None;
        };
        let owner = nearest_accessible_item(popup.parent_item.upgrade()?);
        let owner = if owner.is_accessible() { &owner } else { root };

        Some(Popup {
            owner: self.places.node(owner),
            root: ItemRc::new_root(popup.component.clone()),
            place,
        })
    }

    fn item(&mut self, item: &ItemRc, origin: LogicalPoint) -> NodeId {
        let id = self.places.node(item);
        let (owned, others): (Vec<_>, Vec<_>) =
            self.popups.drain(..).partition(|popup| popup.owner == id);

        self.popups = others;

        let mut children: Vec<NodeId> = accessible_descendents(item)
            .map(|child| self.item(&child, origin))
            .collect();

        children.extend(
            owned
                .iter()
                .map(|popup| self.item(&popup.root, popup.place)),
        );

        let mut node = self.node(item, origin);

        node.set_children(children);
        if is_written_in(item) {
            self.written_in = Some(id);
        }
        self.nodes.push((id, node));

        id
    }

    fn node(&self, item: &ItemRc, origin: LogicalPoint) -> Node {
        let role = role(item);
        let mut node = Node::new(role);

        name(&mut node, item);
        value(&mut node, item, role);
        state(&mut node, item);
        actions(&mut node, item, role);
        node.set_bounds(self.bounds(item, origin));

        node
    }

    fn bounds(&self, item: &ItemRc, origin: LogicalPoint) -> Rect {
        let geometry = item.geometry();
        let start = item.map_to_window(geometry.origin) + origin.to_vector();
        let (x, y) = (f64::from(start.x), f64::from(start.y));
        let (width, height) = (
            f64::from(geometry.size.width),
            f64::from(geometry.size.height),
        );

        Rect {
            x0: x * self.scale,
            y0: y * self.scale,
            x1: (x + width) * self.scale,
            y1: (y + height) * self.scale,
        }
    }
}

fn told(item: &ItemRc, property: AccessibleStringProperty) -> Option<String> {
    item.accessible_string_property(property)
        .map(|words| words.to_string())
}

fn number(item: &ItemRc, property: AccessibleStringProperty) -> Option<f64> {
    item.accessible_string_property(property)?.parse().ok()
}

fn is(item: &ItemRc, property: AccessibleStringProperty) -> bool {
    item.accessible_string_property(property)
        .is_some_and(|words| words == YES)
}

fn role(item: &ItemRc) -> Role {
    if item.downcast::<WindowItem>().is_some() {
        return Role::Window;
    }

    match item.accessible_role() {
        AccessibleRole::Button => Role::Button,
        AccessibleRole::Checkbox => Role::CheckBox,
        AccessibleRole::Combobox => Role::ComboBox,
        AccessibleRole::Groupbox => Role::Group,
        AccessibleRole::Image => Role::Image,
        AccessibleRole::List => Role::ListBox,
        AccessibleRole::ListItem => Role::ListBoxOption,
        AccessibleRole::ProgressIndicator => Role::ProgressIndicator,
        AccessibleRole::RadioButton => Role::RadioButton,
        AccessibleRole::RadioGroup => Role::RadioGroup,
        AccessibleRole::Slider => Role::Slider,
        AccessibleRole::Spinbox => Role::SpinButton,
        AccessibleRole::Switch => Role::Switch,
        AccessibleRole::Tab => Role::Tab,
        AccessibleRole::TabList => Role::TabList,
        AccessibleRole::TabPanel => Role::TabPanel,
        AccessibleRole::Text => Role::Label,
        AccessibleRole::TextInput => field_role(item),
        _ => Role::Unknown,
    }
}

fn field_role(item: &ItemRc) -> Role {
    let Some(field) = find_text_input(item) else {
        return Role::TextInput;
    };
    let field = field.as_pin_ref();

    match field.input_type() {
        InputType::Password => Role::PasswordInput,
        InputType::Search => Role::SearchInput,
        _ if !field.single_line() => Role::MultilineTextInput,
        _ => Role::TextInput,
    }
}

fn is_written_in(item: &ItemRc) -> bool {
    item.accessible_role() == AccessibleRole::TextInput
        && find_text_input(item).is_some_and(|field| field.as_pin_ref().has_focus())
}

fn is_field(role: Role) -> bool {
    matches!(
        role,
        Role::MultilineTextInput | Role::PasswordInput | Role::SearchInput | Role::TextInput
    )
}

fn name(node: &mut Node, item: &ItemRc) {
    if let Some(window) = item.downcast::<WindowItem>() {
        node.set_label(window.as_pin_ref().title().to_string());
    } else if let Some(label) = told(item, AccessibleStringProperty::Label) {
        if node.role() == Role::Label {
            node.set_value(label);
        } else {
            node.set_label(label);
        }
    }
    if let Some(description) = told(item, AccessibleStringProperty::Description) {
        node.set_description(description);
    }
    if let Some(placeholder) = told(item, AccessibleStringProperty::PlaceholderText) {
        node.set_placeholder(placeholder);
    }
}

fn value(node: &mut Node, item: &ItemRc, role: Role) {
    if let Some(least) = number(item, AccessibleStringProperty::ValueMinimum) {
        node.set_min_numeric_value(least);
    }
    if let Some(most) = number(item, AccessibleStringProperty::ValueMaximum) {
        node.set_max_numeric_value(most);
    }
    if let Some(step) = number(item, AccessibleStringProperty::ValueStep) {
        node.set_numeric_value_step(step);
    }

    let written = is_field(role)
        .then(|| find_text_input(item))
        .flatten()
        .map(|field| field.as_pin_ref().text().to_string());

    match written.or_else(|| told(item, AccessibleStringProperty::Value)) {
        Some(value) if is_field(role) => node.set_value(value),
        Some(value) => match value.parse() {
            Ok(number) => node.set_numeric_value(number),
            Err(_) => node.set_value(value),
        },
        None => {}
    }
}

fn state(node: &mut Node, item: &ItemRc) {
    if told(item, AccessibleStringProperty::Enabled).is_some_and(|enabled| enabled != YES) {
        node.set_disabled();
    }
    if is(item, AccessibleStringProperty::ReadOnly) {
        node.set_read_only();
    }
    if is(item, AccessibleStringProperty::Checkable) {
        node.set_toggled(Toggled::from(is(item, AccessibleStringProperty::Checked)));
    }
    if is(item, AccessibleStringProperty::Expandable) {
        node.set_expanded(is(item, AccessibleStringProperty::Expanded));
    }
    if is(item, AccessibleStringProperty::ItemSelectable) {
        node.set_selected(is(item, AccessibleStringProperty::ItemSelected));
    }
    if !item.is_visible() {
        node.set_hidden();
    }
    if item.borrow().as_ref().clips_children() {
        node.set_clips_children();
    }

    match told(item, AccessibleStringProperty::LiveRegion).as_deref() {
        Some("polite") => node.set_live(Live::Polite),
        Some("assertive") => node.set_live(Live::Assertive),
        _ => {}
    }
}

fn actions(node: &mut Node, item: &ItemRc, role: Role) {
    let supported = item.supported_accessibility_actions();
    let offered = [
        (SupportedAccessibilityAction::Default, Action::Click),
        (SupportedAccessibilityAction::Decrement, Action::Decrement),
        (SupportedAccessibilityAction::Increment, Action::Increment),
        (SupportedAccessibilityAction::Expand, Action::Expand),
        (SupportedAccessibilityAction::SetValue, Action::SetValue),
    ];

    for (kind, action) in offered {
        if supported.contains(kind) {
            node.add_action(action);
        }
    }
    if is_field(role) {
        node.add_action(Action::Focus);
    }
}

pub fn wanted(request: &ActionRequest) -> Option<AccessibilityAction> {
    match (request.action, &request.data) {
        (Action::Click, _) => Some(AccessibilityAction::Default),
        (Action::Decrement, _) => Some(AccessibilityAction::Decrement),
        (Action::Increment, _) => Some(AccessibilityAction::Increment),
        (Action::Expand, _) => Some(AccessibilityAction::Expand),
        (Action::SetValue, Some(ActionData::Value(value))) => {
            Some(AccessibilityAction::SetValue(value.as_ref().into()))
        }
        (Action::SetValue, Some(ActionData::NumericValue(value))) => {
            Some(AccessibilityAction::SetValue(slint::format!("{value}")))
        }
        _ => None,
    }
}
