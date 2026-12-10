use crate::tree::{Doctype, Element, ElementNamespace, NodeId, NodeKind, Tree};

const VOID_ELEMENTS: [&str; 15] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "keygen", "link", "meta", "param",
    "source", "track", "wbr",
];

const LITERAL_TEXT_ELEMENTS: [&str; 8] = [
    "iframe",
    "noembed",
    "noframes",
    "noscript",
    "plaintext",
    "script",
    "style",
    "xmp",
];

const NEWLINE_SENSITIVE_ELEMENTS: [&str; 3] = ["pre", "listing", "textarea"];

#[derive(Debug)]
pub(crate) enum RenderError {
    VoidElementHasChildren,
    DoctypeIdentifierHasBothQuotes,
}

enum RenderStep {
    Enter { node: NodeId, literal_text: bool },
    Close(NodeId),
    StopAfterPlaintext,
}

pub(crate) fn render_inner_html(tree: &Tree, node: NodeId) -> Result<String, RenderError> {
    let mut output = String::new();

    for child in tree.children(node) {
        render_node(tree, child, &mut output)?;
    }
    Ok(output)
}

fn render_node(tree: &Tree, root: NodeId, output: &mut String) -> Result<(), RenderError> {
    let mut stack = vec![RenderStep::Enter {
        node: root,
        literal_text: false,
    }];

    while let Some(step) = stack.pop() {
        match step {
            RenderStep::StopAfterPlaintext => return Ok(()),
            RenderStep::Close(node) => {
                if let Some(element) = tree.element(node) {
                    output.push_str("</");
                    output.push_str(&element.name);
                    output.push('>');
                }
            }
            RenderStep::Enter { node, literal_text } => match tree.kind(node) {
                NodeKind::Text(text) if literal_text => output.push_str(text),
                NodeKind::Text(text) => escape_into(output, text),
                NodeKind::Document => push_children(tree, node, false, &mut stack),
                NodeKind::Comment(data) => {
                    output.push_str("<!--");
                    escape_comment_into(output, data);
                    output.push_str("-->");
                }
                NodeKind::Doctype(doctype) => render_doctype(doctype, output)?,
                NodeKind::Element(element) => {
                    render_element_start(tree, node, element, output, &mut stack)?
                }
            },
        }
    }

    Ok(())
}

fn push_children(tree: &Tree, node: NodeId, literal_text: bool, stack: &mut Vec<RenderStep>) {
    stack.extend(tree.children_reversed(node).map(|child| RenderStep::Enter {
        node: child,
        literal_text,
    }));
}

fn render_element_start(
    tree: &Tree,
    node: NodeId,
    element: &Element,
    output: &mut String,
    stack: &mut Vec<RenderStep>,
) -> Result<(), RenderError> {
    output.push('<');
    output.push_str(&element.name);
    for attribute in &element.attributes {
        output.push(' ');
        if let Some(prefix) = &attribute.prefix {
            output.push_str(prefix);
            output.push(':');
        }
        output.push_str(&attribute.key);
        output.push_str("=\"");
        escape_into(output, &attribute.value);
        output.push('"');
    }

    if VOID_ELEMENTS.contains(&element.name.as_str()) {
        if tree.first_child(node).is_some() {
            return Err(RenderError::VoidElementHasChildren);
        }
        output.push_str("/>");
        return Ok(());
    }
    output.push('>');

    let starts_with_newline = tree
        .first_child(node)
        .and_then(|child| tree.text(child))
        .is_some_and(|text| text.starts_with('\n'));

    if starts_with_newline && NEWLINE_SENSITIVE_ELEMENTS.contains(&element.name.as_str()) {
        output.push('\n');
    }

    let literal_text = child_text_nodes_are_literal(tree, node, element);

    if literal_text && element.is_named("plaintext") {
        stack.push(RenderStep::StopAfterPlaintext);
    } else {
        stack.push(RenderStep::Close(node));
    }
    push_children(tree, node, literal_text, stack);
    Ok(())
}

fn child_text_nodes_are_literal(tree: &Tree, node: NodeId, element: &Element) -> bool {
    if element.namespace != ElementNamespace::Html
        || !LITERAL_TEXT_ELEMENTS.contains(&element.name.as_str())
    {
        return false;
    }

    let foreign_ancestor = tree
        .ancestors(node)
        .filter_map(|ancestor| tree.element(ancestor))
        .find(|ancestor| ancestor.namespace != ElementNamespace::Html);
    foreign_ancestor.is_none_or(is_html_integration_point)
}

fn is_html_integration_point(element: &Element) -> bool {
    match element.namespace {
        ElementNamespace::MathMl => {
            element.is_named("annotation-xml")
                && element.any_attribute_value("encoding", |encoding| {
                    encoding.eq_ignore_ascii_case("text/html")
                        || encoding.eq_ignore_ascii_case("application/xhtml+xml")
                })
        }
        ElementNamespace::Svg => {
            matches!(element.name.as_str(), "desc" | "foreignObject" | "title")
        }
        ElementNamespace::Html => false,
    }
}

fn render_doctype(doctype: &Doctype, output: &mut String) -> Result<(), RenderError> {
    output.push_str("<!DOCTYPE ");
    escape_into(output, &doctype.name);
    if !doctype.public_id.is_empty() {
        output.push_str(" PUBLIC ");
        write_doctype_quoted(output, &doctype.public_id)?;
        if !doctype.system_id.is_empty() {
            output.push(' ');
            write_doctype_quoted(output, &doctype.system_id)?;
        }
    } else if !doctype.system_id.is_empty() {
        output.push_str(" SYSTEM ");
        write_doctype_quoted(output, &doctype.system_id)?;
    }
    output.push('>');
    Ok(())
}

fn write_doctype_quoted(output: &mut String, identifier: &str) -> Result<(), RenderError> {
    let quote = if identifier.contains('"') {
        if identifier.contains('\'') {
            return Err(RenderError::DoctypeIdentifierHasBothQuotes);
        }
        '\''
    } else {
        '"'
    };

    output.push(quote);
    output.push_str(&identifier.replace('>', "&gt;"));
    output.push(quote);
    Ok(())
}

fn escape_into(output: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '\'' => output.push_str("&#39;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&#34;"),
            '\r' => output.push_str("&#13;"),
            other => output.push(other),
        }
    }
}

fn escape_comment_into(output: &mut String, data: &str) {
    let mut previous: Option<char> = None;
    for character in data.chars() {
        let after_bang_or_dash = matches!(previous, Some('!' | '-'));

        match character {
            '&' => output.push_str("&amp;"),
            '>' if previous.is_none() || after_bang_or_dash => output.push_str("&gt;"),
            other => output.push(other),
        }
        previous = Some(character);
    }
}
