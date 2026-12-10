use satra_html::{Document, Selection};

const PAGE: &str = r#"<html><body>
<div id="outer">
  <ul id="list">
    <li id="a" class="item">Alpha</li>
    <li id="b" class="item special">Beta <span id="b-span">inner</span></li>
    <li id="c" class="item">Gamma</li>
    <li id="d" class="item last">Delta</li>
  </ul>
  <p id="para">Text <em id="em">emphasis</em></p>
</div>
</body></html>"#;

fn page() -> Selection {
    Document::parse(PAGE).root()
}

fn ids(selection: &Selection) -> Vec<String> {
    selection
        .iter()
        .map(|node| node.attr("id").unwrap_or_else(|| "?".to_owned()))
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
struct CallbackFailed(usize);

#[test]
fn filter_keeps_matching_nodes_in_selection_order() {
    let root = page();

    let items = root.find("li");
    let reversed = root.find("#d").prev_all();

    assert_eq!(ids(&items.filter(".item:not(.special)")), ["a", "c", "d"]);
    assert_eq!(ids(&reversed.filter("#a, #c")), ["c", "a"]);
    assert!(items.filter("li[").is_empty());
    assert!(items.filter("").is_empty());
}

#[test]
fn not_removes_matching_nodes() {
    let root = page();

    let items = root.find("li");

    assert_eq!(ids(&items.not(".special")), ["a", "c", "d"]);
    assert_eq!(ids(&items.not(".special, .last")), ["a", "c"]);
    assert_eq!(ids(&items.not("li[")), ["a", "b", "c", "d"]);
}

#[test]
fn filter_by_receives_index_and_single_node() {
    let root = page();

    let items = root.find("li");
    let mut seen = Vec::new();

    let odd = items
        .filter_by(|index, item| -> Result<bool, CallbackFailed> {
            seen.push((index, item.len(), item.end().is_empty()));
            Ok(index % 2 == 1)
        })
        .unwrap();

    assert_eq!(ids(&odd), ["b", "d"]);
    assert_eq!(
        seen,
        [(0, 1, true), (1, 1, true), (2, 1, true), (3, 1, true)]
    );
    assert_eq!(ids(&odd.end()), ["a", "b", "c", "d"]);
}

#[test]
fn not_by_drops_nodes_where_the_callback_is_true() {
    let root = page();

    let items = root.find("li");
    let kept = items
        .not_by(|_, item| -> Result<bool, CallbackFailed> { Ok(item.is(".special")) })
        .unwrap();

    assert_eq!(ids(&kept), ["a", "c", "d"]);
}

#[test]
fn callback_errors_propagate() {
    let root = page();

    let items = root.find("li");
    let filtered = items.filter_by(|index, _| {
        if index == 2 {
            Err(CallbackFailed(index))
        } else {
            Ok(true)
        }
    });
    let rejected = items.not_by(|index, _| Err::<bool, _>(CallbackFailed(index)));
    let tested = items.is_by(|index, _| Err::<bool, _>(CallbackFailed(index)));

    assert_eq!(filtered.err(), Some(CallbackFailed(2)));
    assert_eq!(rejected.err(), Some(CallbackFailed(0)));
    assert_eq!(tested, Err(CallbackFailed(0)));
}

#[test]
fn is_checks_whether_any_node_matches() {
    let root = page();

    let items = root.find("li");

    assert!(items.is(".special"));
    assert!(items.is("ul > li:last-child"));
    assert!(!items.is(".missing"));
    assert!(!items.is("li["));
    assert!(!items.is(""));
    assert!(!root.find("table").is("*"));
}

#[test]
fn is_by_stops_at_the_first_true() {
    let root = page();

    let items = root.find("li");
    let mut calls = 0;

    let found = items
        .is_by(|_, item| -> Result<bool, CallbackFailed> {
            calls += 1;
            Ok(item.is("#b"))
        })
        .unwrap();
    let none = items
        .is_by(|_, _| -> Result<bool, CallbackFailed> { Ok(false) })
        .unwrap();

    assert!(found);
    assert_eq!(calls, 2);
    assert!(!none);
}

#[test]
fn has_keeps_nodes_with_a_matching_descendant() {
    let root = page();

    let items = root.find("li");
    let containers = root.find("div, ul");

    assert_eq!(ids(&items.has("span")), ["b"]);
    assert_eq!(ids(&containers.has("#b-span")), ["outer", "list"]);
    assert_eq!(ids(&containers.has("em")), ["outer"]);
    assert!(items.has("li").is_empty());
    assert!(items.has("li[").is_empty());
    assert!(root.find("#b").contents().has("*").is_empty());
}

#[test]
fn first_last_and_eq_pick_single_nodes() {
    let root = page();

    let items = root.find("li");

    assert_eq!(ids(&items.first()), ["a"]);
    assert_eq!(ids(&items.last()), ["d"]);
    assert_eq!(ids(&items.eq(1)), ["b"]);
    assert_eq!(ids(&items.eq(-1)), ["d"]);
    assert_eq!(ids(&items.eq(-4)), ["a"]);
    assert!(items.eq(4).is_empty());
    assert!(items.eq(-5).is_empty());
    assert!(items.eq(i64::MIN).is_empty());
    assert!(items.eq(i64::MAX).is_empty());
    assert!(root.find("table").first().is_empty());
    assert!(root.find("table").last().is_empty());
}

#[test]
fn eq_out_of_range_has_no_previous_selection() {
    let root = page();

    let items = root.find("li");

    assert_eq!(items.eq(2).end().len(), 4);
    assert_eq!(items.first().end().len(), 4);
    assert!(items.eq(9).end().is_empty());
    assert!(root.find("table").first().end().is_empty());
}

#[test]
fn end_walks_back_through_the_chain() {
    let root = page();

    let items = root.find("li");
    let special = items.filter(".special");
    let span = special.children();

    assert_eq!(ids(&span), ["b-span"]);
    assert_eq!(ids(&span.end()), ["b"]);
    assert_eq!(ids(&span.end().end()), ["a", "b", "c", "d"]);
    assert_eq!(span.end().end().end().len(), 1);
    assert!(!span.end().end().end().is("*"));
    assert!(span.end().end().end().children().is("html"));
    assert!(span.end().end().end().end().is_empty());
    assert!(root.end().is_empty());
    assert!(root.end().end().is_empty());
}

#[test]
fn every_traversal_records_its_source_for_end() {
    let root = page();

    let beta = root.find("#b");
    let derived = [
        beta.children(),
        beta.children_filtered("span"),
        beta.contents(),
        beta.contents_filtered("span"),
        beta.parent(),
        beta.parent_filtered("ul"),
        beta.parents(),
        beta.parents_filtered("div"),
        beta.parents_until("body"),
        beta.parents_filtered_until("ul", "body"),
        beta.closest("ul"),
        beta.next(),
        beta.next_filtered("li"),
        beta.next_all(),
        beta.next_all_filtered("li"),
        beta.next_until("#d"),
        beta.next_filtered_until("li", "#d"),
        beta.prev(),
        beta.prev_filtered("li"),
        beta.prev_all(),
        beta.prev_all_filtered("li"),
        beta.prev_until("#a"),
        beta.prev_filtered_until("li", "#a"),
        beta.siblings(),
        beta.siblings_filtered("li"),
        beta.find("span"),
        beta.filter("li"),
        beta.not("li"),
        beta.has("span"),
        beta.first(),
        beta.last(),
        beta.eq(0),
    ];

    assert!(
        derived
            .iter()
            .all(|selection| ids(&selection.end()) == ["b"])
    );
}
