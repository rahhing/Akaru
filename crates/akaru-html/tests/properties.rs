use akaru_html::{Document, Selection};

fn parse(html: &str) -> Selection {
    Document::parse(html).root()
}

fn pairs(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn text_concatenates_descendant_text_of_every_node() {
    let root = parse(
        "<ul><li>One <b>bold</b></li><li>Two<!-- hidden --></li></ul><script>var x = 1;</script>",
    );

    let items = root.find("li");

    assert_eq!(items.first().text(), "One bold");
    assert_eq!(items.text(), "One boldTwo");
    assert_eq!(root.find("script").text(), "var x = 1;");
    assert_eq!(root.text(), "One boldTwovar x = 1;");
    assert_eq!(root.find("table").text(), "");
}

#[test]
fn text_keeps_whitespace_and_decodes_entities() {
    let root = parse("<p>\n  a &amp; b&nbsp;&lt;c&gt; &#39;d&#39;\n</p>");

    let text = root.find("p").text();

    assert_eq!(text, "\n  a & b\u{a0}<c> 'd'\n");
}

#[test]
fn text_of_text_nodes_from_contents() {
    let root = parse("<div>lead <i>mid</i> tail</div>");

    let contents = root.find("div").contents();

    assert_eq!(contents.len(), 3);
    assert_eq!(contents.eq(0).text(), "lead ");
    assert_eq!(contents.eq(1).text(), "mid");
    assert_eq!(contents.eq(2).text(), " tail");
    assert_eq!(contents.text(), "lead mid tail");
}

#[test]
fn html_renders_inner_html_of_the_first_node() {
    let root = parse(r#"<div id="x"><b class="y">bold</b> text</div><div>second</div>"#);

    let divs = root.find("div");

    assert_eq!(
        divs.html().as_deref(),
        Some(r#"<b class="y">bold</b> text"#)
    );
    assert_eq!(divs.last().html().as_deref(), Some("second"));
    assert_eq!(root.find("b").contents().html().as_deref(), Some(""));
    assert_eq!(root.find("table").html().as_deref(), Some(""));
}

#[test]
fn html_of_the_document_root_includes_doctype() {
    let root = parse("<!DOCTYPE html><title>T</title><p>x</p>");

    let html = root.html();

    assert_eq!(
        html.as_deref(),
        Some("<!DOCTYPE html><html><head><title>T</title></head><body><p>x</p></body></html>")
    );
}

#[test]
fn html_of_a_fragment_without_doctype() {
    let root = parse("<span>a</span>");

    let html = root.html();

    assert_eq!(
        html.as_deref(),
        Some("<html><head></head><body><span>a</span></body></html>")
    );
}

#[test]
fn html_escapes_like_go_html_render() {
    let root = parse(r#"<p title="a'b&quot;c&amp;d">x &amp; y &lt; 'q' "r"&#13;</p>"#);

    let html = root.find("body").html();

    assert_eq!(
        html.as_deref(),
        Some(r#"<p title="a&#39;b&#34;c&amp;d">x &amp; y &lt; &#39;q&#39; &#34;r&#34;&#13;</p>"#)
    );
}

#[test]
fn html_renders_void_elements_self_closed() {
    let root = parse(r#"<div><br><img src="x.png" alt=""><input type="text" disabled></div>"#);

    let html = root.find("div").html();

    assert_eq!(
        html.as_deref(),
        Some(r#"<br/><img src="x.png" alt=""/><input type="text" disabled=""/>"#)
    );
}

#[test]
fn html_fails_like_go_for_void_named_foreign_elements_with_children() {
    let root = parse("<svg><source>x</source></svg><p>after</p>");

    let svg = root.find("svg");

    assert_eq!(svg.html(), None);
    assert_eq!(root.find("body").html(), None);
    assert_eq!(svg.find("source").text(), "x");
    assert_eq!(root.find("p").html().as_deref(), Some("after"));
}

#[test]
fn html_keeps_raw_text_inside_script_and_style() {
    let root =
        parse(r#"<div><script>if (a < b && c > "d") {}</script><style>a > b {}</style></div>"#);

    let div = root.find("div").html();
    let script = root.find("script").html();

    assert_eq!(
        div.as_deref(),
        Some(r#"<script>if (a < b && c > "d") {}</script><style>a > b {}</style>"#)
    );
    assert_eq!(
        script.as_deref(),
        Some("if (a &lt; b &amp;&amp; c &gt; &#34;d&#34;) {}")
    );
}

#[test]
fn html_renders_comments_with_minimal_escaping() {
    let root = parse("<div><!-- a > b & c --><!--x->y--><!--!>--></div>");

    let html = root.find("div").html();

    assert_eq!(
        html.as_deref(),
        Some("<!-- a > b &amp; c --><!--x-&gt;y--><!--!&gt;-->")
    );
}

#[test]
fn html_restores_the_leading_newline_of_pre() {
    let root = parse("<div><pre>\n\nfoo</pre><textarea>\nbar</textarea></div>");

    let html = root.find("div").html();

    assert_eq!(
        html.as_deref(),
        Some("<pre>\n\nfoo</pre><textarea>bar</textarea>")
    );
}

#[test]
fn template_contents_are_children_of_the_template() {
    let root = parse(r#"<template id="t"><div class="x">a</div><p>b</p></template>"#);

    let template = root.find("template");

    assert_eq!(template.children().len(), 2);
    assert_eq!(root.find("template div.x").len(), 1);
    assert_eq!(
        template.html().as_deref(),
        Some(r#"<div class="x">a</div><p>b</p>"#)
    );
    assert_eq!(template.text(), "ab");
}

#[test]
fn foreign_attributes_render_with_their_prefix() {
    let root = parse(r##"<svg viewBox="0 0 1 1"><a xlink:href="#q">x</a></svg>"##);

    let svg = root.find("svg");

    assert_eq!(svg.attr("viewBox").as_deref(), Some("0 0 1 1"));
    assert_eq!(svg.children().attrs(), pairs(&[("href", "#q")]));
    assert_eq!(svg.html().as_deref(), Some(r##"<a xlink:href="#q">x</a>"##));
}

#[test]
fn attr_reads_the_first_node() {
    let root = parse(
        r#"<a id="one" href="?a=1&amp;b=2" DATA-X="up">1</a><a id="two" href="/two">2</a><a id="dup" x="1" x="2">3</a>"#,
    );

    let links = root.find("a");

    assert_eq!(links.attr("href").as_deref(), Some("?a=1&b=2"));
    assert_eq!(links.attr("id").as_deref(), Some("one"));
    assert_eq!(links.attr("data-x").as_deref(), Some("up"));
    assert_eq!(links.attr("DATA-X"), None);
    assert_eq!(links.attr("missing"), None);
    assert_eq!(links.last().attr("x").as_deref(), Some("1"));
    assert_eq!(root.find("table").attr("id"), None);
    assert_eq!(links.contents().attr("id"), None);
    assert_eq!(root.attr("id"), None);
}

#[test]
fn attrs_list_the_first_node_in_document_order() {
    let root = parse(r#"<a id="link" href="/x" data-id="42" data-title="T" title="t">x</a>"#);

    let link = root.find("a");

    assert_eq!(
        link.attrs(),
        pairs(&[
            ("id", "link"),
            ("href", "/x"),
            ("data-id", "42"),
            ("data-title", "T"),
            ("title", "t"),
        ])
    );
    assert!(root.find("table").attrs().is_empty());
    assert!(link.contents().attrs().is_empty());
    assert!(root.attrs().is_empty());
}

#[test]
fn data_reads_data_attributes() {
    let root = parse(
        r#"<a href="/x" data-id="42" data-title="T" data-episode-number="7">x</a><p>plain</p>"#,
    );

    let link = root.find("a");
    let plain = root.find("p");

    assert_eq!(link.data("id").as_deref(), Some("42"));
    assert_eq!(link.data("episode-number").as_deref(), Some("7"));
    assert_eq!(link.data("missing"), None);
    assert_eq!(
        link.data_all(),
        Some(pairs(&[
            ("data-id", "42"),
            ("data-title", "T"),
            ("data-episode-number", "7"),
        ]))
    );
    assert_eq!(plain.data_all(), Some(Vec::new()));
    assert_eq!(plain.contents().data_all(), Some(Vec::new()));
    assert_eq!(root.find("table").data_all(), None);
    assert_eq!(root.find("table").data("id"), None);
}

#[test]
fn length_counts_nodes() {
    let root = parse("<p>a</p><p>b</p><p>c</p>");

    let paragraphs = root.find("p");

    assert_eq!(paragraphs.len(), 3);
    assert!(!paragraphs.is_empty());
    assert_eq!(root.len(), 1);
}

#[test]
fn documents_and_selections_are_cheap_to_clone() {
    let document = Document::parse("<p>a</p>");

    let copy = document.clone();
    let paragraphs = copy.root().find("p");
    let paragraphs_copy = paragraphs.clone();

    drop(document);

    assert_eq!(paragraphs_copy.text(), "a");
    assert_eq!(paragraphs.html().as_deref(), Some("a"));
}

#[test]
fn tag_name_borrows_the_first_element_name_without_skipping_text() {
    let root = parse("<P>lead <b>bold</b><!-- note --></P>");
    let paragraph = root.find("p");
    assert_eq!(root.tag_name(), None);
    assert_eq!(paragraph.tag_name(), Some("p"));
    assert_eq!(paragraph.contents().tag_name(), None);
    assert_eq!(paragraph.contents().eq(1).tag_name(), Some("b"));
    assert_eq!(paragraph.contents().last().tag_name(), None);
    assert_eq!(root.find("aside").tag_name(), None);
}
