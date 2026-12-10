use std::{borrow::Cow, cell::RefCell, rc::Rc};

use html5ever::{
    Attribute as ParsedAttribute, LocalName, Namespace, ParseOpts, QualName, local_name, ns,
    parse_document,
    tendril::{StrTendril, TendrilSink},
    tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink},
};

use crate::tree::{Attribute, Doctype, Element, ElementNamespace, NodeId, NodeKind, Tree};

pub(crate) fn parse_html(html: &str) -> Tree {
    parse_document(TreeBuilderSink::new(), ParseOpts::default()).one(html)
}

#[derive(Clone)]
struct SinkHandle {
    id: NodeId,
    name: Rc<QualName>,
    annotation_xml_integration_point: bool,
}

struct TreeBuilderSink {
    tree: RefCell<Tree>,
    unnamed: Rc<QualName>,
}

impl TreeBuilderSink {
    fn new() -> TreeBuilderSink {
        TreeBuilderSink {
            tree: RefCell::new(Tree::new()),
            unnamed: Rc::new(QualName::new(None, ns!(), local_name!(""))),
        }
    }

    fn unnamed_handle(&self, id: NodeId) -> SinkHandle {
        SinkHandle {
            id,
            name: Rc::clone(&self.unnamed),
            annotation_xml_integration_point: false,
        }
    }

    fn create_node(&self, kind: NodeKind) -> SinkHandle {
        let id = self.tree.borrow_mut().push(kind);
        self.unnamed_handle(id)
    }
}

fn element_namespace(namespace: &Namespace) -> ElementNamespace {
    if *namespace == ns!(svg) {
        ElementNamespace::Svg
    } else if *namespace == ns!(mathml) {
        ElementNamespace::MathMl
    } else {
        ElementNamespace::Html
    }
}

fn convert_attribute(attribute: ParsedAttribute) -> Attribute {
    Attribute {
        prefix: attribute.name.prefix.map(|prefix| prefix.to_string()),
        key: attribute.name.local.to_string(),
        value: attribute.value.to_string(),
    }
}

fn append_text(tree: &mut Tree, parent: NodeId, text: &str) {
    if let Some(last) = tree.last_child(parent)
        && let NodeKind::Text(existing) = tree.kind_mut(last)
    {
        existing.push_str(text);
        return;
    }

    let node = tree.push(NodeKind::Text(text.to_owned()));

    tree.append_child(parent, node);
}

fn insert_text_before(tree: &mut Tree, sibling: NodeId, text: &str) {
    if let Some(previous) = tree.previous_sibling(sibling)
        && let NodeKind::Text(existing) = tree.kind_mut(previous)
    {
        existing.push_str(text);
        return;
    }

    let node = tree.push(NodeKind::Text(text.to_owned()));

    tree.insert_before(sibling, node);
}

impl TreeSink for TreeBuilderSink {
    type Handle = SinkHandle;
    type Output = Tree;
    type ElemName<'a>
        = &'a QualName
    where
        Self: 'a;

    fn finish(self) -> Tree {
        self.tree.into_inner()
    }

    fn parse_error(&self, _message: Cow<'static, str>) {}

    fn get_document(&self) -> SinkHandle {
        self.unnamed_handle(NodeId::DOCUMENT)
    }

    fn elem_name<'a>(&'a self, target: &'a SinkHandle) -> &'a QualName {
        &target.name
    }

    fn create_element(
        &self,
        name: QualName,
        attrs: Vec<ParsedAttribute>,
        flags: ElementFlags,
    ) -> SinkHandle {
        let element = Element {
            name: name.local.to_string(),
            namespace: element_namespace(&name.ns),
            attributes: attrs.into_iter().map(convert_attribute).collect(),
        };
        let id = self.tree.borrow_mut().push(NodeKind::Element(element));

        SinkHandle {
            id,
            name: Rc::new(name),
            annotation_xml_integration_point: flags.mathml_annotation_xml_integration_point,
        }
    }

    fn create_comment(&self, text: StrTendril) -> SinkHandle {
        self.create_node(NodeKind::Comment(text.to_string()))
    }

    fn create_pi(&self, target: StrTendril, data: StrTendril) -> SinkHandle {
        self.create_node(NodeKind::Comment(format!("?{target} {data}?")))
    }

    fn append(&self, parent: &SinkHandle, child: NodeOrText<SinkHandle>) {
        let mut tree = self.tree.borrow_mut();
        match child {
            NodeOrText::AppendNode(node) => tree.append_child(parent.id, node.id),
            NodeOrText::AppendText(text) => append_text(&mut tree, parent.id, &text),
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &SinkHandle,
        prev_element: &SinkHandle,
        child: NodeOrText<SinkHandle>,
    ) {
        let element_has_parent = self.tree.borrow().parent(element.id).is_some();
        if element_has_parent {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        public_id: StrTendril,
        system_id: StrTendril,
    ) {
        let mut tree = self.tree.borrow_mut();

        let doctype = tree.push(NodeKind::Doctype(Doctype {
            name: name.to_string(),
            public_id: public_id.to_string(),
            system_id: system_id.to_string(),
        }));

        tree.append_child(NodeId::DOCUMENT, doctype);
    }

    fn get_template_contents(&self, target: &SinkHandle) -> SinkHandle {
        target.clone()
    }

    fn same_node(&self, x: &SinkHandle, y: &SinkHandle) -> bool {
        x.id == y.id
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &SinkHandle, new_node: NodeOrText<SinkHandle>) {
        let mut tree = self.tree.borrow_mut();
        match new_node {
            NodeOrText::AppendNode(node) => tree.insert_before(sibling.id, node.id),
            NodeOrText::AppendText(text) => insert_text_before(&mut tree, sibling.id, &text),
        }
    }

    fn add_attrs_if_missing(&self, target: &SinkHandle, attrs: Vec<ParsedAttribute>) {
        let mut tree = self.tree.borrow_mut();

        let NodeKind::Element(element) = tree.kind_mut(target.id) else {
            return;
        };

        for attribute in attrs {
            let local: &LocalName = &attribute.name.local;
            let already_present = element
                .attributes
                .iter()
                .any(|existing| existing.key == **local);
            if !already_present {
                element.attributes.push(convert_attribute(attribute));
            }
        }
    }

    fn remove_from_parent(&self, target: &SinkHandle) {
        self.tree.borrow_mut().detach(target.id);
    }

    fn reparent_children(&self, node: &SinkHandle, new_parent: &SinkHandle) {
        self.tree
            .borrow_mut()
            .reparent_children(node.id, new_parent.id);
    }

    fn is_mathml_annotation_xml_integration_point(&self, handle: &SinkHandle) -> bool {
        handle.annotation_xml_integration_point
    }

    fn allow_declarative_shadow_roots(&self, _intended_parent: &SinkHandle) -> bool {
        false
    }
}
