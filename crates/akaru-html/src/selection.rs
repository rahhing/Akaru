use std::{collections::HashSet, rc::Rc};

use crate::{
    parse::parse_html,
    render::render_inner_html,
    selector::Matcher,
    tree::{NodeId, Tree},
};

#[derive(Clone)]
pub struct Document {
    tree: Rc<Tree>,
}

impl Document {
    pub fn parse(html: &str) -> Document {
        Document {
            tree: Rc::new(parse_html(html)),
        }
    }

    pub fn root(&self) -> Selection {
        Selection::detached(self.clone(), vec![NodeId::DOCUMENT])
    }
}

#[derive(Clone)]
pub struct Selection {
    state: Rc<SelectionState>,
}

struct SelectionState {
    document: Document,
    nodes: Vec<NodeId>,
    previous: Option<Selection>,
}

impl Drop for SelectionState {
    fn drop(&mut self) {
        let mut previous = self.previous.take();
        while let Some(selection) = previous {
            previous = match Rc::try_unwrap(selection.state) {
                Ok(mut state) => state.previous.take(),
                Err(_) => None,
            };
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Following,
    Preceding,
}

enum SiblingRange<'until> {
    Adjacent,
    All,
    Until(&'until Matcher),
}

impl Selection {
    fn detached(document: Document, nodes: Vec<NodeId>) -> Selection {
        Selection {
            state: Rc::new(SelectionState {
                document,
                nodes,
                previous: None,
            }),
        }
    }

    fn derive(&self, nodes: Vec<NodeId>) -> Selection {
        Selection {
            state: Rc::new(SelectionState {
                document: self.state.document.clone(),
                nodes,
                previous: Some(self.clone()),
            }),
        }
    }

    fn tree(&self) -> &Tree {
        &self.state.document.tree
    }

    fn nodes(&self) -> &[NodeId] {
        &self.state.nodes
    }

    fn first_node(&self) -> Option<NodeId> {
        self.nodes().first().copied()
    }

    fn single(&self, node: NodeId) -> Selection {
        Selection::detached(self.state.document.clone(), vec![node])
    }

    fn collect_unique(
        &self,
        mut produce: impl FnMut(&Tree, NodeId, &mut Vec<NodeId>),
    ) -> Vec<NodeId> {
        let tree = self.tree();
        let mut result = Vec::new();

        if let [single] = self.nodes() {
            produce(tree, *single, &mut result);
            return result;
        }

        let mut seen = HashSet::new();
        let mut batch = Vec::new();

        for &node in self.nodes() {
            produce(tree, node, &mut batch);
            result.extend(batch.drain(..).filter(|&found| seen.insert(found)));
        }
        result
    }

    fn keep_matching(&self, nodes: Vec<NodeId>, selector: &str) -> Vec<NodeId> {
        let matcher = Matcher::compile(selector);
        let tree = self.tree();
        nodes
            .into_iter()
            .filter(|&node| matcher.matches(tree, node))
            .collect()
    }

    fn derive_filtered(&self, nodes: Vec<NodeId>, selector: &str) -> Selection {
        self.derive(self.keep_matching(nodes, selector))
    }

    pub fn len(&self) -> usize {
        self.nodes().len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes().is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = Selection> + use<> {
        let state = Rc::clone(&self.state);
        (0..state.nodes.len())
            .map(move |index| Selection::detached(state.document.clone(), vec![state.nodes[index]]))
    }

    pub fn find(&self, selector: &str) -> Selection {
        let matcher = Matcher::compile(selector);

        if !matcher.is_valid() {
            return self.derive(Vec::new());
        }

        let nodes = self.collect_unique(|tree, node, found| {
            for child in tree.element_children(node) {
                found.extend(
                    tree.subtree(child)
                        .filter(|&candidate| matcher.matches(tree, candidate)),
                );
            }
        });
        self.derive(nodes)
    }

    fn child_elements(&self) -> Vec<NodeId> {
        self.collect_unique(|tree, node, found| found.extend(tree.element_children(node)))
    }

    pub fn children(&self) -> Selection {
        self.derive(self.child_elements())
    }

    pub fn children_filtered(&self, selector: &str) -> Selection {
        self.derive_filtered(self.child_elements(), selector)
    }

    pub fn contents(&self) -> Selection {
        let nodes = self.collect_unique(|tree, node, found| found.extend(tree.children(node)));
        self.derive(nodes)
    }

    pub fn contents_filtered(&self, selector: &str) -> Selection {
        if selector.is_empty() {
            self.contents()
        } else {
            self.children_filtered(selector)
        }
    }

    fn parent_elements(&self) -> Vec<NodeId> {
        self.collect_unique(|tree, node, found| {
            found.extend(tree.parent(node).filter(|&parent| tree.is_element(parent)));
        })
    }

    pub fn parent(&self) -> Selection {
        self.derive(self.parent_elements())
    }

    pub fn parent_filtered(&self, selector: &str) -> Selection {
        self.derive_filtered(self.parent_elements(), selector)
    }

    fn ancestor_elements(&self, until: Option<&Matcher>) -> Vec<NodeId> {
        self.collect_unique(|tree, node, found| {
            for ancestor in tree.ancestors(node) {
                if until.is_some_and(|until| until.matches(tree, ancestor)) {
                    break;
                }
                if tree.is_element(ancestor) {
                    found.push(ancestor);
                }
            }
        })
    }

    pub fn parents(&self) -> Selection {
        self.derive(self.ancestor_elements(None))
    }

    pub fn parents_filtered(&self, selector: &str) -> Selection {
        self.derive_filtered(self.ancestor_elements(None), selector)
    }

    pub fn parents_until(&self, until: &str) -> Selection {
        let until = Matcher::compile(until);
        self.derive(self.ancestor_elements(Some(&until)))
    }

    pub fn parents_filtered_until(&self, filter: &str, until: &str) -> Selection {
        let until = Matcher::compile(until);
        self.derive_filtered(self.ancestor_elements(Some(&until)), filter)
    }

    pub fn closest(&self, selector: &str) -> Selection {
        let matcher = Matcher::compile(selector);
        let nodes = self.collect_unique(|tree, node, found| {
            found.extend(
                tree.self_and_ancestors(node)
                    .find(|&candidate| matcher.matches(tree, candidate)),
            );
        });
        self.derive(nodes)
    }

    fn sibling_elements(&self, direction: Direction, range: SiblingRange<'_>) -> Vec<NodeId> {
        self.collect_unique(|tree, node, found| {
            if tree.parent(node).is_none() {
                return;
            }

            let siblings: Box<dyn Iterator<Item = NodeId>> = match direction {
                Direction::Following => Box::new(tree.following_siblings(node)),
                Direction::Preceding => Box::new(tree.preceding_siblings(node)),
            };
            let mut elements = siblings.filter(|&sibling| tree.is_element(sibling));
            match range {
                SiblingRange::Adjacent => found.extend(elements.next()),
                SiblingRange::All => found.extend(elements),
                SiblingRange::Until(until) => {
                    found.extend(elements.take_while(|&sibling| !until.matches(tree, sibling)))
                }
            }
        })
    }

    fn all_siblings(&self) -> Vec<NodeId> {
        self.collect_unique(|tree, node, found| {
            let Some(parent) = tree.parent(node) else {
                return;
            };

            found.extend(
                tree.element_children(parent)
                    .filter(|&sibling| sibling != node),
            );
        })
    }

    pub fn next(&self) -> Selection {
        self.derive(self.sibling_elements(Direction::Following, SiblingRange::Adjacent))
    }

    pub fn next_filtered(&self, selector: &str) -> Selection {
        let nodes = self.sibling_elements(Direction::Following, SiblingRange::Adjacent);
        self.derive_filtered(nodes, selector)
    }

    pub fn next_all(&self) -> Selection {
        self.derive(self.sibling_elements(Direction::Following, SiblingRange::All))
    }

    pub fn next_all_filtered(&self, selector: &str) -> Selection {
        let nodes = self.sibling_elements(Direction::Following, SiblingRange::All);
        self.derive_filtered(nodes, selector)
    }

    pub fn next_until(&self, until: &str) -> Selection {
        let until = Matcher::compile(until);
        self.derive(self.sibling_elements(Direction::Following, SiblingRange::Until(&until)))
    }

    pub fn next_filtered_until(&self, filter: &str, until: &str) -> Selection {
        let until = Matcher::compile(until);
        let nodes = self.sibling_elements(Direction::Following, SiblingRange::Until(&until));
        self.derive_filtered(nodes, filter)
    }

    pub fn prev(&self) -> Selection {
        self.derive(self.sibling_elements(Direction::Preceding, SiblingRange::Adjacent))
    }

    pub fn prev_filtered(&self, selector: &str) -> Selection {
        let nodes = self.sibling_elements(Direction::Preceding, SiblingRange::Adjacent);
        self.derive_filtered(nodes, selector)
    }

    pub fn prev_all(&self) -> Selection {
        self.derive(self.sibling_elements(Direction::Preceding, SiblingRange::All))
    }

    pub fn prev_all_filtered(&self, selector: &str) -> Selection {
        let nodes = self.sibling_elements(Direction::Preceding, SiblingRange::All);
        self.derive_filtered(nodes, selector)
    }

    pub fn prev_until(&self, until: &str) -> Selection {
        let until = Matcher::compile(until);
        self.derive(self.sibling_elements(Direction::Preceding, SiblingRange::Until(&until)))
    }

    pub fn prev_filtered_until(&self, filter: &str, until: &str) -> Selection {
        let until = Matcher::compile(until);
        let nodes = self.sibling_elements(Direction::Preceding, SiblingRange::Until(&until));
        self.derive_filtered(nodes, filter)
    }

    pub fn siblings(&self) -> Selection {
        self.derive(self.all_siblings())
    }

    pub fn siblings_filtered(&self, selector: &str) -> Selection {
        self.derive_filtered(self.all_siblings(), selector)
    }

    pub fn filter(&self, selector: &str) -> Selection {
        self.derive_filtered(self.nodes().to_vec(), selector)
    }

    fn winnow_by<E>(
        &self,
        keep_when: bool,
        mut predicate: impl FnMut(usize, &Selection) -> Result<bool, E>,
    ) -> Result<Selection, E> {
        let mut kept = Vec::new();

        for (index, &node) in self.nodes().iter().enumerate() {
            if predicate(index, &self.single(node))? == keep_when {
                kept.push(node);
            }
        }
        Ok(self.derive(kept))
    }

    pub fn filter_by<E>(
        &self,
        predicate: impl FnMut(usize, &Selection) -> Result<bool, E>,
    ) -> Result<Selection, E> {
        self.winnow_by(true, predicate)
    }

    pub fn not(&self, selector: &str) -> Selection {
        let matcher = Matcher::compile(selector);
        let tree = self.tree();

        let nodes = self
            .nodes()
            .iter()
            .copied()
            .filter(|&node| !matcher.matches(tree, node))
            .collect();
        self.derive(nodes)
    }

    pub fn not_by<E>(
        &self,
        predicate: impl FnMut(usize, &Selection) -> Result<bool, E>,
    ) -> Result<Selection, E> {
        self.winnow_by(false, predicate)
    }

    pub fn is(&self, selector: &str) -> bool {
        let matcher = Matcher::compile(selector);
        let tree = self.tree();
        self.nodes().iter().any(|&node| matcher.matches(tree, node))
    }

    pub fn is_by<E>(
        &self,
        mut predicate: impl FnMut(usize, &Selection) -> Result<bool, E>,
    ) -> Result<bool, E> {
        for (index, &node) in self.nodes().iter().enumerate() {
            if predicate(index, &self.single(node))? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn has(&self, selector: &str) -> Selection {
        let matcher = Matcher::compile(selector);
        let tree = self.tree();

        let nodes = self
            .nodes()
            .iter()
            .copied()
            .filter(|&node| {
                tree.element_children(node).any(|child| {
                    tree.subtree(child)
                        .any(|candidate| matcher.matches(tree, candidate))
                })
            })
            .collect();
        self.derive(nodes)
    }

    pub fn first(&self) -> Selection {
        self.eq(0)
    }

    pub fn last(&self) -> Selection {
        self.eq(-1)
    }

    pub fn eq(&self, index: i64) -> Selection {
        let length = i64::try_from(self.len()).unwrap_or(i64::MAX);
        let resolved = if index < 0 { index + length } else { index };

        match usize::try_from(resolved)
            .ok()
            .and_then(|position| self.nodes().get(position))
        {
            Some(&node) => self.derive(vec![node]),
            None => Selection::detached(self.state.document.clone(), Vec::new()),
        }
    }

    pub fn end(&self) -> Selection {
        match &self.state.previous {
            Some(previous) => previous.clone(),
            None => Selection::detached(self.state.document.clone(), Vec::new()),
        }
    }

    pub fn text(&self) -> String {
        let tree = self.tree();
        let mut text = String::new();

        for &node in self.nodes() {
            tree.append_all_text(node, &mut text);
        }
        text
    }

    pub fn html(&self) -> Option<String> {
        match self.first_node() {
            Some(node) => render_inner_html(self.tree(), node).ok(),
            None => Some(String::new()),
        }
    }

    /// Borrow the tag of the first node, without parsing a CSS selector.
    /// Documents, text, comments and empty selections have no tag.
    pub fn tag_name(&self) -> Option<&str> {
        Some(self.tree().element(self.first_node()?)?.name.as_str())
    }

    pub fn attr(&self, name: &str) -> Option<String> {
        let node = self.first_node()?;
        self.tree()
            .element(node)?
            .attribute(name)
            .map(str::to_owned)
    }

    pub fn attrs(&self) -> Vec<(String, String)> {
        self.first_node()
            .and_then(|node| self.tree().element(node))
            .map(|element| {
                element
                    .attributes
                    .iter()
                    .map(|attribute| (attribute.key.clone(), attribute.value.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn data(&self, name: &str) -> Option<String> {
        self.attr(&format!("data-{name}"))
    }

    pub fn data_all(&self) -> Option<Vec<(String, String)>> {
        self.first_node()?;

        let data = self
            .attrs()
            .into_iter()
            .filter(|(key, _)| key.starts_with("data-"))
            .collect();
        Some(data)
    }
}
