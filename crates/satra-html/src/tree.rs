#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) struct NodeId(usize);

impl NodeId {
    pub(crate) const DOCUMENT: NodeId = NodeId(0);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ElementNamespace {
    Html,
    Svg,
    MathMl,
}

#[derive(Debug)]
pub(crate) struct Attribute {
    pub(crate) prefix: Option<String>,
    pub(crate) key: String,
    pub(crate) value: String,
}

#[derive(Debug)]
pub(crate) struct Element {
    pub(crate) name: String,
    pub(crate) namespace: ElementNamespace,
    pub(crate) attributes: Vec<Attribute>,
}

impl Element {
    pub(crate) fn attribute(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|attribute| attribute.key == key)
            .map(|attribute| attribute.value.as_str())
    }

    pub(crate) fn has_attribute(&self, key: &str) -> bool {
        self.attributes.iter().any(|attribute| attribute.key == key)
    }

    pub(crate) fn any_attribute_value(&self, key: &str, accept: impl Fn(&str) -> bool) -> bool {
        self.attributes
            .iter()
            .any(|attribute| attribute.key == key && accept(&attribute.value))
    }

    pub(crate) fn is_named(&self, name: &str) -> bool {
        self.name == name
    }
}

#[derive(Debug)]
pub(crate) struct Doctype {
    pub(crate) name: String,
    pub(crate) public_id: String,
    pub(crate) system_id: String,
}

#[derive(Debug)]
pub(crate) enum NodeKind {
    Document,
    Doctype(Doctype),
    Element(Element),
    Text(String),
    Comment(String),
}

#[derive(Clone, Copy, Debug, Default)]
struct Links {
    parent: Option<NodeId>,
    first_child: Option<NodeId>,
    last_child: Option<NodeId>,
    previous_sibling: Option<NodeId>,
    next_sibling: Option<NodeId>,
}

#[derive(Debug)]
struct Node {
    links: Links,
    kind: NodeKind,
}

#[derive(Debug)]
pub(crate) struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    pub(crate) fn new() -> Tree {
        Tree {
            nodes: vec![Node {
                links: Links::default(),
                kind: NodeKind::Document,
            }],
        }
    }

    pub(crate) fn kind(&self, node: NodeId) -> &NodeKind {
        &self.nodes[node.0].kind
    }

    pub(crate) fn kind_mut(&mut self, node: NodeId) -> &mut NodeKind {
        &mut self.nodes[node.0].kind
    }

    pub(crate) fn element(&self, node: NodeId) -> Option<&Element> {
        match self.kind(node) {
            NodeKind::Element(element) => Some(element),
            _ => None,
        }
    }

    pub(crate) fn is_element(&self, node: NodeId) -> bool {
        matches!(self.kind(node), NodeKind::Element(_))
    }

    pub(crate) fn text(&self, node: NodeId) -> Option<&str> {
        match self.kind(node) {
            NodeKind::Text(text) => Some(text),
            _ => None,
        }
    }

    pub(crate) fn parent(&self, node: NodeId) -> Option<NodeId> {
        self.nodes[node.0].links.parent
    }

    pub(crate) fn first_child(&self, node: NodeId) -> Option<NodeId> {
        self.nodes[node.0].links.first_child
    }

    pub(crate) fn last_child(&self, node: NodeId) -> Option<NodeId> {
        self.nodes[node.0].links.last_child
    }

    pub(crate) fn next_sibling(&self, node: NodeId) -> Option<NodeId> {
        self.nodes[node.0].links.next_sibling
    }

    pub(crate) fn previous_sibling(&self, node: NodeId) -> Option<NodeId> {
        self.nodes[node.0].links.previous_sibling
    }

    pub(crate) fn children(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.first_child(node), |&child| self.next_sibling(child))
    }

    pub(crate) fn children_reversed(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.last_child(node), |&child| self.previous_sibling(child))
    }

    pub(crate) fn following_siblings(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.next_sibling(node), |&sibling| {
            self.next_sibling(sibling)
        })
    }

    pub(crate) fn preceding_siblings(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.previous_sibling(node), |&sibling| {
            self.previous_sibling(sibling)
        })
    }

    pub(crate) fn ancestors(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self.parent(node), |&ancestor| self.parent(ancestor))
    }

    pub(crate) fn self_and_ancestors(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(Some(node), |&ancestor| self.parent(ancestor))
    }

    pub(crate) fn subtree(&self, root: NodeId) -> Subtree<'_> {
        Subtree {
            tree: self,
            root,
            next: Some(root),
        }
    }

    pub(crate) fn descendants(&self, root: NodeId) -> Subtree<'_> {
        Subtree {
            tree: self,
            root,
            next: self.first_child(root),
        }
    }

    pub(crate) fn element_children(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.children(node).filter(|&child| self.is_element(child))
    }

    pub(crate) fn append_all_text(&self, root: NodeId, output: &mut String) {
        for node in self.subtree(root) {
            if let Some(text) = self.text(node) {
                output.push_str(text);
            }
        }
    }

    pub(crate) fn append_own_text(&self, node: NodeId, output: &mut String) {
        for child in self.children(node) {
            if let Some(text) = self.text(child) {
                output.push_str(text);
            }
        }
    }

    fn preorder_successor(&self, node: NodeId, root: NodeId) -> Option<NodeId> {
        if let Some(child) = self.first_child(node) {
            return Some(child);
        }

        let mut cursor = node;
        loop {
            if cursor == root {
                return None;
            }
            if let Some(sibling) = self.next_sibling(cursor) {
                return Some(sibling);
            }
            cursor = self.parent(cursor)?;
        }
    }

    pub(crate) fn push(&mut self, kind: NodeKind) -> NodeId {
        let id = NodeId(self.nodes.len());

        self.nodes.push(Node {
            links: Links::default(),
            kind,
        });
        id
    }

    pub(crate) fn detach(&mut self, node: NodeId) {
        let Links {
            parent,
            previous_sibling,
            next_sibling,
            ..
        } = self.nodes[node.0].links;
        let Some(parent) = parent else {
            return;
        };

        match previous_sibling {
            Some(previous) => self.nodes[previous.0].links.next_sibling = next_sibling,
            None => self.nodes[parent.0].links.first_child = next_sibling,
        }
        match next_sibling {
            Some(next) => self.nodes[next.0].links.previous_sibling = previous_sibling,
            None => self.nodes[parent.0].links.last_child = previous_sibling,
        }

        let links = &mut self.nodes[node.0].links;

        links.parent = None;
        links.previous_sibling = None;
        links.next_sibling = None;
    }

    pub(crate) fn append_child(&mut self, parent: NodeId, child: NodeId) {
        self.detach(child);

        let last_child = self.nodes[parent.0].links.last_child;
        let links = &mut self.nodes[child.0].links;

        links.parent = Some(parent);
        links.previous_sibling = last_child;
        links.next_sibling = None;

        match last_child {
            Some(last) => self.nodes[last.0].links.next_sibling = Some(child),
            None => self.nodes[parent.0].links.first_child = Some(child),
        }
        self.nodes[parent.0].links.last_child = Some(child);
    }

    pub(crate) fn insert_before(&mut self, sibling: NodeId, child: NodeId) {
        self.detach(child);

        let Some(parent) = self.parent(sibling) else {
            return;
        };
        let previous_sibling = self.previous_sibling(sibling);
        let links = &mut self.nodes[child.0].links;

        links.parent = Some(parent);
        links.previous_sibling = previous_sibling;
        links.next_sibling = Some(sibling);

        self.nodes[sibling.0].links.previous_sibling = Some(child);
        match previous_sibling {
            Some(previous) => self.nodes[previous.0].links.next_sibling = Some(child),
            None => self.nodes[parent.0].links.first_child = Some(child),
        }
    }

    pub(crate) fn reparent_children(&mut self, from: NodeId, to: NodeId) {
        while let Some(child) = self.first_child(from) {
            self.append_child(to, child);
        }
    }
}

pub(crate) struct Subtree<'tree> {
    tree: &'tree Tree,
    root: NodeId,
    next: Option<NodeId>,
}

impl Iterator for Subtree<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let current = self.next?;

        self.next = self.tree.preorder_successor(current, self.root);
        Some(current)
    }
}
