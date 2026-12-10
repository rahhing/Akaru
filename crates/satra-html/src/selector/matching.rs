use super::{
    AttributeOperation, AttributeSelector, Combinator, NthSelector, Selector, SelectorGroup,
};
use crate::tree::{Element, NodeId, NodeKind, Tree};

const CLASS_SEPARATORS: [char; 5] = [' ', '\t', '\r', '\n', '\x0c'];

pub(super) fn simple_lowercase(text: &str) -> String {
    text.chars().map(simple_lowercase_char).collect()
}

fn simple_lowercase_char(character: char) -> char {
    character.to_lowercase().next().unwrap_or(character)
}

fn single_case_mapping(mut mapping: impl Iterator<Item = char>, original: char) -> char {
    match (mapping.next(), mapping.next()) {
        (Some(mapped), None) => mapped,
        _ => original,
    }
}

fn chars_equal_ignoring_case(left: char, right: char) -> bool {
    left == right
        || single_case_mapping(left.to_lowercase(), left)
            == single_case_mapping(right.to_lowercase(), right)
        || single_case_mapping(left.to_uppercase(), left)
            == single_case_mapping(right.to_uppercase(), right)
}

fn equal_fold(left: &str, right: &str) -> bool {
    left.chars().count() == right.chars().count()
        && left
            .chars()
            .zip(right.chars())
            .all(|(left, right)| chars_equal_ignoring_case(left, right))
}

fn values_equal(actual: &str, expected: &str, ignore_case: bool) -> bool {
    if ignore_case {
        equal_fold(actual, expected)
    } else {
        actual == expected
    }
}

fn includes_word(expected: &str, list: &str, ignore_case: bool) -> bool {
    let mut remaining = list;

    while !remaining.is_empty() {
        match remaining.find(CLASS_SEPARATORS) {
            None => return values_equal(remaining, expected, ignore_case),
            Some(separator) => {
                if values_equal(&remaining[..separator], expected, ignore_case) {
                    return true;
                }
                remaining = &remaining[separator + 1..];
            }
        }
    }
    false
}

fn dash_matches(actual: &str, expected: &str, ignore_case: bool) -> bool {
    if values_equal(actual, expected, ignore_case) {
        return true;
    }
    if actual.len() <= expected.len() || actual.as_bytes()[expected.len()] != b'-' {
        return false;
    }
    actual
        .get(..expected.len())
        .is_some_and(|head| values_equal(head, expected, ignore_case))
}

fn affix_matches(
    actual: &str,
    expected: &str,
    ignore_case: bool,
    test: impl Fn(&str, &str) -> bool,
) -> bool {
    if actual.trim().is_empty() {
        return false;
    }
    if ignore_case {
        test(&simple_lowercase(actual), &simple_lowercase(expected))
    } else {
        test(actual, expected)
    }
}

fn node_text(tree: &Tree, node: NodeId) -> String {
    let mut text = String::new();

    match tree.kind(node) {
        NodeKind::Text(data) => text.push_str(data),
        NodeKind::Element(_) => tree.append_all_text(node, &mut text),
        NodeKind::Document | NodeKind::Doctype(_) | NodeKind::Comment(_) => {}
    }
    text
}

fn own_text(tree: &Tree, node: NodeId) -> String {
    let mut text = String::new();

    tree.append_own_text(node, &mut text);
    text
}

fn selected_text(tree: &Tree, node: NodeId, own: bool) -> String {
    if own {
        own_text(tree, node)
    } else {
        node_text(tree, node)
    }
}

impl SelectorGroup {
    pub(super) fn matches(&self, tree: &Tree, node: NodeId) -> bool {
        self.0.iter().any(|selector| selector.matches(tree, node))
    }
}

impl Selector {
    fn matches(&self, tree: &Tree, node: NodeId) -> bool {
        match self {
            Selector::Universal => tree.is_element(node),
            Selector::Tag(name) => tree
                .element(node)
                .is_some_and(|element| element.name == *name),
            Selector::Id(id) => tree
                .element(node)
                .is_some_and(|element| element.any_attribute_value("id", |value| value == id)),
            Selector::Class(class) => tree.element(node).is_some_and(|element| {
                element.any_attribute_value("class", |value| includes_word(class, value, false))
            }),
            Selector::Attribute(attribute) => tree
                .element(node)
                .is_some_and(|element| attribute.matches(element)),
            Selector::Never => false,
            Selector::Not(group) => tree.is_element(node) && !group.matches(tree, node),
            Selector::Has(group) => {
                tree.is_element(node)
                    && tree
                        .descendants(node)
                        .any(|descendant| group.matches(tree, descendant))
            }
            Selector::HasChild(group) => {
                tree.is_element(node) && tree.children(node).any(|child| group.matches(tree, child))
            }
            Selector::Contains { needle, own_text } => {
                simple_lowercase(&selected_text(tree, node, *own_text)).contains(needle.as_str())
            }
            Selector::Matches { pattern, own_text } => {
                pattern.is_match(&selected_text(tree, node, *own_text))
            }
            Selector::Nth(nth) => nth.matches(tree, node),
            Selector::OnlyChild { of_type } => only_child_matches(tree, node, *of_type),
            Selector::Input => tree.element(node).is_some_and(|element| {
                matches!(
                    element.name.as_str(),
                    "input" | "select" | "textarea" | "button"
                )
            }),
            Selector::Empty => empty_matches(tree, node),
            Selector::Root => {
                tree.is_element(node)
                    && tree
                        .parent(node)
                        .is_some_and(|parent| matches!(tree.kind(parent), NodeKind::Document))
            }
            Selector::Link => tree.element(node).is_some_and(|element| {
                matches!(element.name.as_str(), "a" | "area" | "link")
                    && element.has_attribute("href")
            }),
            Selector::Lang(language) => lang_matches(tree, node, language),
            Selector::Enabled => enabled_matches(tree, node),
            Selector::Disabled => disabled_matches(tree, node),
            Selector::Checked => tree.element(node).is_some_and(checked_matches),
            Selector::Compound(selectors) => selectors
                .iter()
                .all(|selector| selector.matches(tree, node)),
            Selector::Combined {
                left,
                combinator,
                right,
            } => right.matches(tree, node) && combinator_matches(tree, node, left, *combinator),
        }
    }
}

fn combinator_matches(tree: &Tree, node: NodeId, left: &Selector, combinator: Combinator) -> bool {
    match combinator {
        Combinator::Descendant => tree
            .ancestors(node)
            .any(|ancestor| left.matches(tree, ancestor)),
        Combinator::Child => tree
            .parent(node)
            .is_some_and(|parent| left.matches(tree, parent)),
        Combinator::Adjacent => tree
            .preceding_siblings(node)
            .find(|&sibling| {
                !matches!(tree.kind(sibling), NodeKind::Text(_) | NodeKind::Comment(_))
            })
            .is_some_and(|sibling| left.matches(tree, sibling)),
        Combinator::General => tree
            .preceding_siblings(node)
            .any(|sibling| left.matches(tree, sibling)),
    }
}

impl AttributeSelector {
    fn matches(&self, element: &Element) -> bool {
        let key = self.key.as_str();
        let ignore_case = self.ignore_case;
        match &self.operation {
            AttributeOperation::Exists => element.has_attribute(key),
            AttributeOperation::Equals(expected) => element
                .any_attribute_value(key, |actual| values_equal(actual, expected, ignore_case)),
            AttributeOperation::NotEquals(expected) => !element
                .any_attribute_value(key, |actual| values_equal(actual, expected, ignore_case)),
            AttributeOperation::Includes(expected) => element
                .any_attribute_value(key, |actual| includes_word(expected, actual, ignore_case)),
            AttributeOperation::DashMatch(expected) => element
                .any_attribute_value(key, |actual| dash_matches(actual, expected, ignore_case)),
            AttributeOperation::Prefix(expected) => element.any_attribute_value(key, |actual| {
                affix_matches(actual, expected, ignore_case, |actual, expected| {
                    actual.starts_with(expected)
                })
            }),
            AttributeOperation::Suffix(expected) => element.any_attribute_value(key, |actual| {
                affix_matches(actual, expected, ignore_case, |actual, expected| {
                    actual.ends_with(expected)
                })
            }),
            AttributeOperation::Substring(expected) => element.any_attribute_value(key, |actual| {
                affix_matches(actual, expected, ignore_case, |actual, expected| {
                    actual.contains(expected)
                })
            }),
            AttributeOperation::Pattern(pattern) => {
                element.any_attribute_value(key, |actual| pattern.is_match(actual))
            }
        }
    }
}

fn counted_siblings<'tree>(
    tree: &'tree Tree,
    siblings: impl Iterator<Item = NodeId> + 'tree,
    name: &'tree str,
    of_type: bool,
) -> impl Iterator<Item = NodeId> + 'tree {
    siblings.filter(move |&sibling| {
        tree.element(sibling)
            .is_some_and(|element| !of_type || element.name == name)
    })
}

impl NthSelector {
    fn matches(&self, tree: &Tree, node: NodeId) -> bool {
        let Some(element) = tree.element(node) else {
            return false;
        };
        let Some(parent) = tree.parent(node) else {
            return false;
        };
        let name = element.name.as_str();

        if self.step == 0 {
            return self.simple_matches(tree, node, parent, name);
        }

        let mut position = None;
        let mut count: i64 = 0;

        for sibling in counted_siblings(tree, tree.children(parent), name, self.of_type) {
            count = count.wrapping_add(1);
            if sibling == node {
                position = Some(count);
                if !self.from_end {
                    break;
                }
            }
        }

        let Some(mut index) = position else {
            return false;
        };

        if self.from_end {
            index = count.wrapping_sub(index).wrapping_add(1);
        }
        index = index.wrapping_sub(self.offset);
        index.wrapping_rem(self.step) == 0 && index.wrapping_div(self.step) >= 0
    }

    fn simple_matches(&self, tree: &Tree, node: NodeId, parent: NodeId, name: &str) -> bool {
        let siblings: Box<dyn Iterator<Item = NodeId> + '_> = if self.from_end {
            Box::new(tree.children_reversed(parent))
        } else {
            Box::new(tree.children(parent))
        };

        let mut count: i64 = 0;

        for sibling in counted_siblings(tree, siblings, name, self.of_type) {
            count = count.wrapping_add(1);
            if sibling == node {
                return count == self.offset;
            }
            if count >= self.offset {
                return false;
            }
        }
        false
    }
}

fn only_child_matches(tree: &Tree, node: NodeId, of_type: bool) -> bool {
    let Some(element) = tree.element(node) else {
        return false;
    };
    let Some(parent) = tree.parent(node) else {
        return false;
    };

    counted_siblings(tree, tree.children(parent), &element.name, of_type)
        .take(2)
        .count()
        == 1
}

fn empty_matches(tree: &Tree, node: NodeId) -> bool {
    tree.is_element(node)
        && tree.children(node).all(|child| match tree.kind(child) {
            NodeKind::Element(_) => false,
            NodeKind::Text(text) => text.trim().is_empty(),
            NodeKind::Document | NodeKind::Doctype(_) | NodeKind::Comment(_) => true,
        })
}

fn lang_matches(tree: &Tree, node: NodeId, language: &str) -> bool {
    let dashed_prefix = format!("{language}-");
    tree.self_and_ancestors(node).any(|ancestor| {
        tree.element(ancestor).is_some_and(|element| {
            element.any_attribute_value("lang", |value| {
                value == language || value.starts_with(&dashed_prefix)
            })
        })
    })
}

fn element_named<'tree>(tree: &'tree Tree, node: NodeId, name: &str) -> Option<&'tree Element> {
    tree.element(node).filter(|element| element.is_named(name))
}

fn has_legend_before(tree: &Tree, node: NodeId) -> bool {
    tree.preceding_siblings(node)
        .any(|sibling| element_named(tree, sibling, "legend").is_some())
}

fn in_disabled_fieldset(tree: &Tree, node: NodeId) -> bool {
    let mut current = node;

    while let Some(parent) = tree.parent(current) {
        let parent_is_disabled_fieldset = element_named(tree, parent, "fieldset")
            .is_some_and(|fieldset| fieldset.has_attribute("disabled"));
        let current_is_legend = element_named(tree, current, "legend").is_some();

        if parent_is_disabled_fieldset && (!current_is_legend || has_legend_before(tree, current)) {
            return true;
        }
        current = parent;
    }
    false
}

fn enabled_matches(tree: &Tree, node: NodeId) -> bool {
    let Some(element) = tree.element(node) else {
        return false;
    };
    match element.name.as_str() {
        "a" | "area" | "link" => element.has_attribute("href"),
        "optgroup" | "menuitem" | "fieldset" => !element.has_attribute("disabled"),
        "button" | "input" | "select" | "textarea" | "option" => {
            !element.has_attribute("disabled") && !in_disabled_fieldset(tree, node)
        }
        _ => false,
    }
}

fn disabled_matches(tree: &Tree, node: NodeId) -> bool {
    let Some(element) = tree.element(node) else {
        return false;
    };
    match element.name.as_str() {
        "optgroup" | "menuitem" | "fieldset" => element.has_attribute("disabled"),
        "button" | "input" | "select" | "textarea" | "option" => {
            element.has_attribute("disabled") || in_disabled_fieldset(tree, node)
        }
        _ => false,
    }
}

fn checked_matches(element: &Element) -> bool {
    match element.name.as_str() {
        "input" | "menuitem" => {
            element.has_attribute("checked")
                && element.any_attribute_value("type", |kind| {
                    let kind = kind.to_ascii_lowercase();
                    kind == "checkbox" || kind == "radio"
                })
        }
        "option" => element.has_attribute("selected"),
        _ => false,
    }
}
