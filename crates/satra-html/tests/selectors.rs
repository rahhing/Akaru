use satra_html::{Document, Selection, SelectorError, validate_selector};

const PAGE: &str = r#"<html lang="en"><body>
<div id="main" class="content box" data-role="main page" lang="en-US">
  <h1 id="title" class="title">Hello World</h1>
  <p id="p1" class="text first">First paragraph with <a id="l1" href="/one" hreflang="en-GB">One</a></p>
  <!-- comment -->
  <p id="p2" class="text">Second <span id="s1">SPAN text</span> tail</p>
  <p id="p3" class="text  extra" title="">  </p>
  <div id="empty"></div>
  <div id="ws">
  </div>
  <a id="l2" name="anchor">No href</a>
  <span id="s2" class="group/item">slash</span>
  <span id="123" class="123">digits</span>
</div>
<form id="form">
  <input id="i1" type="checkbox" checked>
  <input id="i2" type="Radio">
  <input id="i3" type="text" disabled>
  <select id="sel"><option id="o1">A</option><option id="o2" selected>B</option></select>
  <textarea id="ta"></textarea>
  <button id="btn">Go</button>
  <fieldset id="fs" disabled><legend id="lg"><input id="i4"></legend><input id="i5"></fieldset>
</form>
<ol id="ol"><li id="n1">1</li><li id="n2">2</li><li id="n3">3</li><li id="n4">4</li><li id="n5">5</li></ol>
<table id="tbl"><tr><td id="t1">x</td><th id="t2">y</th><td id="t3">z</td></tr></table>
</body></html>"#;

fn page() -> Selection {
    Document::parse(PAGE).root()
}

fn select(root: &Selection, selector: &str) -> Vec<String> {
    root.find(selector)
        .iter()
        .map(|node| node.attr("id").unwrap_or_else(|| "?".to_owned()))
        .collect()
}

fn assert_selects(root: &Selection, selector: &str, expected: &[&str]) {
    assert_eq!(select(root, selector), expected, "selector {selector:?}");
}

#[test]
fn universal_and_type_selectors() {
    let root = page();

    assert_selects(&root, "#ol *", &["n1", "n2", "n3", "n4", "n5"]);
    assert_selects(&root, "#ol > *", &["n1", "n2", "n3", "n4", "n5"]);
    assert_selects(&root, "LI", &["n1", "n2", "n3", "n4", "n5"]);
    assert_selects(&root, "h1", &["title"]);
}

#[test]
fn id_selectors_accept_names_and_escapes() {
    let root = page();

    assert_selects(&root, "#title", &["title"]);
    assert_selects(&root, "#123", &["123"]);
    assert_selects(&root, r"#\31 23", &["123"]);
    assert_selects(&root, "h1#title", &["title"]);
    assert_selects(&root, "p#title", &[]);
}

#[test]
fn class_selectors() {
    let root = page();

    assert_selects(&root, ".text", &["p1", "p2", "p3"]);
    assert_selects(&root, ".text.first", &["p1"]);
    assert_selects(&root, ".extra", &["p3"]);
    assert_selects(&root, r".group\/item", &["s2"]);
    assert_selects(&root, r".\31 23", &["123"]);
    assert_selects(&root, ".Text", &[]);
}

#[test]
fn attribute_presence_and_equality() {
    let root = page();

    assert_selects(&root, "[data-role]", &["main"]);
    assert_selects(&root, "a[href]", &["l1"]);
    assert_selects(&root, "[title]", &["p3"]);
    assert_selects(&root, r#"[data-role="main page"]"#, &["main"]);
    assert_selects(&root, "[data-role='main page']", &["main"]);
    assert_selects(&root, r#"[ data-role = "main page" ]"#, &["main"]);
    assert_selects(&root, "[data-role=main]", &[]);
    assert_selects(&root, "a[name=anchor]", &["l2"]);
    assert_selects(&root, r#"[DATA-ROLE="main page"]"#, &["main"]);
    assert_selects(&root, r#"[data-role="main\20 page"]"#, &["main"]);
}

#[test]
fn attribute_word_and_dash_operators() {
    let root = page();

    assert_selects(&root, "[data-role~=page]", &["main"]);
    assert_selects(&root, "[data-role~=pag]", &[]);
    assert_selects(&root, "[class~=extra]", &["p3"]);
    assert_selects(&root, "[hreflang|=en]", &["l1"]);
    assert_selects(&root, "[hreflang|=e]", &[]);
}

#[test]
fn attribute_substring_operators() {
    let root = page();

    assert_selects(&root, r#"a[href^="/o"]"#, &["l1"]);
    assert_selects(&root, "[href^='/']", &["l1"]);
    assert_selects(&root, "[href$=ne]", &["l1"]);
    assert_selects(&root, "[class*=xtr]", &["p3"]);
    assert_selects(&root, r#"[class*="group/"]"#, &["s2"]);
    assert_selects(&root, r#"[title^=""]"#, &[]);
    assert_selects(&root, r#"[title*=""]"#, &[]);
    assert_selects(&root, r#"[hreflang$=""]"#, &["l1"]);
}

#[test]
fn attribute_not_equal_matches_missing_attributes() {
    let root = page();

    assert_selects(&root, r#"p[class!="text"]"#, &["p1", "p3"]);
    assert_selects(&root, "#ol li[class!=x]", &["n1", "n2", "n3", "n4", "n5"]);
}

#[test]
fn attribute_regex_and_case_flag() {
    let root = page();

    assert_selects(&root, "[href#=^/o.e$]", &["l1"]);
    assert_selects(&root, "[id#=(^n[24]$)]", &["n2", "n4"]);
    assert_selects(&root, r#"[data-role="MAIN PAGE" i]"#, &["main"]);
    assert_selects(&root, r#"[data-role="MAIN PAGE"]"#, &[]);
    assert_selects(&root, "[hreflang^=EN I]", &["l1"]);
}

#[test]
fn combinators() {
    let root = page();

    assert_selects(&root, "#main > p", &["p1", "p2", "p3"]);
    assert_selects(&root, "#main>p", &["p1", "p2", "p3"]);
    assert_selects(&root, "#main p a", &["l1"]);
    assert_selects(&root, "body > p", &[]);
    assert_selects(&root, "h1 + p", &["p1"]);
    assert_selects(&root, "#p1 + p", &["p2"]);
    assert_selects(&root, "#p1+p", &["p2"]);
    assert_selects(&root, "h1 ~ p", &["p1", "p2", "p3"]);
    assert_selects(&root, "#p2 ~ a", &["l2"]);
    assert_selects(&root, "#p2 ~ span", &["s2", "123"]);
    assert_selects(&root, "#ol /* comment */ li:first-child", &["n1"]);
}

#[test]
fn groups_select_in_document_order_without_duplicates() {
    let root = page();

    assert_selects(&root, "span, h1", &["title", "s1", "s2", "123"]);
    assert_selects(&root, "#n2,#n1 , #n2", &["n1", "n2"]);
}

#[test]
fn negation_and_relational_pseudo_classes() {
    let root = page();

    assert_selects(&root, "#main > :not(p, div)", &["title", "l2", "s2", "123"]);
    assert_selects(&root, "p.text:not(.first)", &["p2", "p3"]);
    assert_selects(&root, "p:has(a)", &["p1"]);
    assert_selects(&root, "p:has(span, a)", &["p1", "p2"]);
    assert_selects(&root, "#main:haschild(h1)", &["main"]);
    assert_selects(&root, "body:haschild(h1)", &[]);
    assert_selects(&root, "div:has(> h1)", &[]);
}

#[test]
fn text_pseudo_classes() {
    let root = page();

    assert_selects(&root, r#"p:contains("paragraph")"#, &["p1"]);
    assert_selects(&root, "p:contains(SPAN)", &["p2"]);
    assert_selects(&root, "p:contains('span text')", &["p2"]);
    assert_selects(&root, "p:containsOwn(span)", &[]);
    assert_selects(&root, "span:containsOwn(span)", &["s1"]);
    assert_selects(&root, "#ol li:matches(^[24]$)", &["n2", "n4"]);
    assert_selects(&root, "p:matchesOwn(^Second)", &["p2"]);
    assert_selects(&root, "p:matches(^Second)", &["p2"]);
}

#[test]
fn contains_also_matches_text_nodes_like_goquery() {
    let root = page();

    let found = root.find("#p2").find(":contains('span')");

    assert_eq!(found.len(), 2);
    assert!(found.first().is("span"));
    assert!(!found.last().is("*"));
    assert_eq!(found.last().text(), "SPAN text");
    assert!(root.find("#p2").contents().is(":contains('tail')"));
}

#[test]
fn nth_child_forms() {
    let root = page();

    assert_selects(&root, "#ol li:nth-child(2)", &["n2"]);
    assert_selects(&root, "#ol li:nth-child(odd)", &["n1", "n3", "n5"]);
    assert_selects(&root, "#ol li:nth-child(EVEN)", &["n2", "n4"]);
    assert_selects(&root, "#ol li:nth-child(2n+1)", &["n1", "n3", "n5"]);
    assert_selects(&root, "#ol li:nth-child( 2n + 1 )", &["n1", "n3", "n5"]);
    assert_selects(&root, "#ol li:nth-child(-n+2)", &["n1", "n2"]);
    assert_selects(
        &root,
        "#ol li:nth-child(n)",
        &["n1", "n2", "n3", "n4", "n5"],
    );
    assert_selects(&root, "#ol li:nth-child(3n)", &["n3"]);
    assert_selects(&root, "#ol li:nth-child(+3)", &["n3"]);
    assert_selects(&root, "#ol li:nth-child(-2n+5)", &["n1", "n3", "n5"]);
    assert_selects(&root, "#ol li:nth-child(2n-1)", &["n1", "n3", "n5"]);
    assert_selects(&root, "#ol li:nth-child(0)", &[]);
    assert_selects(&root, "#ol li:nth-child(-1)", &[]);
    assert_selects(&root, "#ol li:nth-last-child(1)", &["n5"]);
    assert_selects(&root, "#ol li:nth-last-child(2n)", &["n2", "n4"]);
    assert_selects(&root, "#ol li:first-child", &["n1"]);
    assert_selects(&root, "#ol li:last-child", &["n5"]);
}

#[test]
fn of_type_and_only_pseudo_classes() {
    let root = page();

    assert_selects(&root, "#tbl td:nth-of-type(2)", &["t3"]);
    assert_selects(&root, "#tbl td:nth-last-of-type(1)", &["t3"]);
    assert_selects(&root, "#tbl td:first-of-type", &["t1"]);
    assert_selects(&root, "#tbl td:last-of-type", &["t3"]);
    assert_selects(&root, "#tbl :only-of-type", &["?", "?", "t2"]);
    assert_selects(&root, "#ol li:only-child", &[]);
    assert_selects(&root, "#p2 :only-child", &["s1"]);
}

#[test]
fn state_and_structure_pseudo_classes() {
    let root = page();

    assert_selects(&root, "#main :empty", &["p3", "empty", "ws"]);

    assert!(root.find(":root").is("html"));
    assert_eq!(root.find(":root").len(), 1);

    assert_selects(
        &root,
        "#form :input",
        &["i1", "i2", "i3", "sel", "ta", "btn", "i4", "i5"],
    );
    assert_selects(&root, ":link", &["l1"]);
    assert_selects(&root, "#main h1:lang(en)", &["title"]);
    assert_selects(&root, "#main:lang(en-us)", &[]);
    assert_selects(
        &root,
        "#form :enabled",
        &["i1", "i2", "sel", "o1", "o2", "ta", "btn", "i4"],
    );
    assert_selects(&root, "#form :disabled", &["i3", "fs", "i5"]);
    assert_selects(&root, ":checked", &["i1", "o2"]);
    assert_selects(&root, "a:hover", &[]);
    assert_selects(&root, "a:visited, a:active, a:focus, a:target", &[]);
}

#[test]
fn invalid_selectors_match_nothing() {
    let root = page();

    let invalid = [
        "",
        "[",
        "a[",
        "a[href",
        "a[href=]",
        "[data-id=123]",
        "a[href%=x]",
        "a[href=x y]",
        ":first",
        "li:eq(1)",
        "::before",
        "a::after",
        "::foo",
        ":nth-child(x)",
        ":nth-child(99999999999999999999)",
        "div,",
        "> a",
        ":not()",
        ":not(a",
        "a)",
        ":contains(",
        ":contains('x",
        ":matches(",
        ":matches(*)",
        "a\\",
        "*|*",
        "li:first",
    ];

    for selector in invalid {
        assert!(validate_selector(selector).is_err(), "{selector:?}");
        assert!(root.find(selector).is_empty(), "{selector:?}");
        assert!(!root.find("li").is(selector), "{selector:?}");
        assert!(root.find("li").filter(selector).is_empty(), "{selector:?}");
        assert!(root.find("li").has(selector).is_empty(), "{selector:?}");
        assert!(root.find("li").closest(selector).is_empty(), "{selector:?}");
        assert_eq!(root.find("li").not(selector).len(), 5, "{selector:?}");
    }
}

#[test]
fn invalid_selectors_report_specific_errors() {
    assert!(matches!(
        validate_selector(""),
        Err(SelectorError::ExpectedSelector { position: 0 })
    ));
    assert!(matches!(
        validate_selector("[data-id=123]"),
        Err(SelectorError::ExpectedIdentifier { .. })
    ));
    assert!(matches!(
        validate_selector("a[href%=x]"),
        Err(SelectorError::UnsupportedAttributeOperator { ref operator }) if operator == "%="
    ));
    assert!(matches!(
        validate_selector("option:first"),
        Err(SelectorError::UnknownPseudoClass { ref name }) if name == "first"
    ));
    assert!(matches!(
        validate_selector("p::before"),
        Err(SelectorError::PseudoElement { ref name }) if name == "before"
    ));
    assert!(matches!(
        validate_selector(":nth-child(99999999999999999999)"),
        Err(SelectorError::IntegerOutOfRange { .. })
    ));
    assert!(matches!(
        validate_selector(":matches(*)"),
        Err(SelectorError::InvalidPattern { .. })
    ));
    assert!(matches!(
        validate_selector(":contains('x"),
        Err(SelectorError::UnterminatedString { .. })
    ));
    assert!(matches!(
        validate_selector("a)"),
        Err(SelectorError::TrailingInput { position: 1 })
    ));
}

#[test]
fn pathological_selectors_are_rejected_without_overflowing() {
    let nested = format!("{}a{}", ":not(".repeat(10_000), ")".repeat(10_000));
    let long = "a ".repeat(10_000);

    assert!(matches!(
        validate_selector(&nested),
        Err(SelectorError::NestingTooDeep { .. })
    ));
    assert!(matches!(
        validate_selector(&long),
        Err(SelectorError::TooManyCompoundSelectors { .. })
    ));
    assert!(page().find(&nested).is_empty());
    assert!(page().find(&long).is_empty());
    assert!(validate_selector(&format!("{}a{}", ":not(".repeat(8), ")".repeat(8))).is_ok());
}

#[test]
fn selectors_work_with_every_filtering_method() {
    let root = page();

    let items = root.find("#ol li");

    assert_eq!(items.filter(":nth-child(odd)").len(), 3);
    assert_eq!(items.not(":nth-child(odd)").len(), 2);
    assert!(items.is(":last-child"));
    assert_eq!(
        items.eq(2).closest("ol:has(li)").attr("id").as_deref(),
        Some("ol")
    );
    assert_eq!(
        root.find("#main").children_filtered("p:not(.first)").len(),
        2
    );
}
